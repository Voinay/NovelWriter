//! 账号选择与授权生命周期。断开只撤销本应用的使用选择，不调用 CLI 全局 logout。
//! 保留断开时的活动选择，使未授权写作明确失败，唯有 UseApi 会恢复原有路由。

use super::{codex, google, model_error, process, rpc, valid_id, Login, Model, Provider};
use crate::response::{AppError, AppResult};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use tokio::sync::{watch, Semaphore};

static INSTALLED: OnceLock<Arc<Runtime>> = OnceLock::new();

pub(crate) fn install(root: PathBuf) {
    let _ = INSTALLED.set(Arc::new(Runtime::new(root)));
}

pub(crate) fn installed() -> Option<Arc<Runtime>> {
    INSTALLED.get().cloned()
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct Choice {
    pub provider: Provider,
    pub model: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preferences {
    active: Option<Choice>,
    linked: HashSet<Provider>,
}

#[derive(Default)]
struct State {
    catalogs: HashMap<Provider, Vec<Model>>,
    pending: HashMap<Provider, (Login, watch::Sender<bool>)>,
    revision: u64,
}

#[derive(Serialize)]
struct Card {
    linked: bool,
    connected: bool,
    pending: bool,
    models: Vec<Model>,
}

#[derive(Serialize)]
pub(crate) struct View {
    active: Option<Choice>,
    chatgpt: Card,
    google: Card,
    revision: u64,
}

impl State {
    fn view(&mut self, prefs: Preferences) -> View {
        self.revision += 1;
        let card = |p| {
            let linked = prefs.linked.contains(&p);
            let models = self.catalogs.get(&p).cloned().unwrap_or_default();
            Card {
                linked,
                connected: linked && !models.is_empty(),
                pending: self.pending.contains_key(&p),
                models,
            }
        };
        View {
            chatgpt: card(Provider::Chatgpt),
            google: card(Provider::Google),
            active: prefs.active,
            revision: self.revision,
        }
    }
}

/// Renderer 只能选择已验证的模型，不能提交命令、目录、URL 或密钥。
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Request {
    Status,
    Connect { provider: Provider },
    Refresh { provider: Provider },
    Reauthorize { provider: Provider },
    Cancel { provider: Provider },
    Disconnect { provider: Provider },
    Select { provider: Provider, model: String },
    UseApi,
}

pub(crate) struct Runtime {
    root: PathBuf,
    state: Mutex<State>,
    changed: watch::Sender<()>,
    slots: Semaphore,
    pub(super) open: fn(&Path, Provider, bool) -> AppResult<rpc::Rpc>,
}

fn cancelled() -> AppError {
    AppError::invalid("操作已取消，账号或写作模型可能已切换。")
}
fn busy() -> AppError {
    AppError::invalid("该账号正在连接，请等待或取消登录。")
}

impl Runtime {
    pub(super) fn new(root: PathBuf) -> Self {
        Self {
            root,
            state: Mutex::default(),
            changed: watch::channel(()).0,
            slots: Semaphore::new(2),
            open: process::open,
        }
    }

    fn lock(&self) -> AppResult<MutexGuard<'_, State>> {
        self.state.lock().map_err(|_| process::storage_error())
    }

    fn prefs(&self) -> AppResult<Preferences> {
        let path = self.root.join("selection.json");
        match std::fs::read(&path) {
            Ok(data) => {
                let prefs: Preferences = serde_json::from_slice(&data).map_err(|_| process::storage_error())?;
                if prefs.active.as_ref().is_some_and(|s| !valid_id(&s.model)) {
                    return Err(model_error());
                }
                Ok(prefs)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Preferences::default()),
            Err(_) => Err(process::storage_error()),
        }
    }

    fn persist(&self, prefs: &Preferences) -> AppResult<()> {
        process::private_dir(&self.root)?;
        let data = serde_json::to_vec(prefs).map_err(|_| process::storage_error())?;
        process::replace(&self.root.join("selection.json"), &data)
    }

    pub(crate) async fn handle(&self, request: Request) -> AppResult<View> {
        match request {
            Request::Connect { provider } => self.connect(provider, Login::Connect).await,
            Request::Reauthorize { provider } => self.connect(provider, Login::Renew).await,
            Request::Refresh { provider } => self.connect(provider, Login::Check).await,
            action => self.change(action),
        }
    }

    fn change(&self, action: Request) -> AppResult<View> {
        let mut state = self.lock()?;
        let mut prefs = self.prefs()?;
        match action {
            Request::Status => {}
            Request::Cancel { provider } => {
                if let Some((_, token)) = state.pending.remove(&provider) {
                    token.send_replace(true);
                }
            }
            Request::Disconnect { provider } => {
                prefs.linked.remove(&provider);
                self.persist(&prefs)?;
                if let Some((_, token)) = state.pending.remove(&provider) {
                    token.send_replace(true);
                }
                state.catalogs.remove(&provider);
                if prefs.active.as_ref().is_some_and(|a| a.provider == provider) {
                    self.changed.send_replace(());
                }
            }
            Request::Select { provider, model } => {
                if state.pending.contains_key(&provider) {
                    return Err(busy());
                }
                if !prefs.linked.contains(&provider)
                    || !state.catalogs.get(&provider).is_some_and(|v| v.iter().any(|m| m.id == model))
                {
                    return Err(model_error());
                }
                prefs.active = Some(Choice { provider, model });
                self.persist(&prefs)?;
                self.changed.send_replace(());
            }
            Request::UseApi => {
                prefs.active = None;
                self.persist(&prefs)?;
                self.changed.send_replace(());
            }
            _ => return Err(AppError::invalid("未知的账号操作")),
        }
        Ok(state.view(prefs))
    }

    async fn connect(&self, provider: Provider, mode: Login) -> AppResult<View> {
        let (token, mut cancel) = watch::channel(false);
        {
            let mut state = self.lock()?;
            if state.pending.contains_key(&provider) {
                return Err(busy());
            }
            let prefs = self.prefs()?;
            if mode == Login::Check && !prefs.linked.contains(&provider) {
                return Err(rpc::signed_out());
            }
            if mode == Login::Renew && prefs.active.as_ref().is_some_and(|a| a.provider == provider) {
                self.changed.send_replace(());
            }
            state.pending.insert(provider, (mode, token));
        }
        let discovery = async {
            let mut client = (self.open)(&self.root, provider, mode != Login::Check)?;
            match provider {
                Provider::Chatgpt => codex::discover(&mut client, mode).await,
                Provider::Google => google::discover(&mut client, mode).await,
            }
        };
        let seconds = if mode == Login::Check { 30 } else { 180 };
        let result = tokio::select! {
            biased;
            _=cancel.changed()=>return Err(cancelled()),
            value=tokio::time::timeout(Duration::from_secs(seconds),discovery)=>
                value.unwrap_or_else(|_|Err(AppError::llm("账号连接超时，请检查浏览器授权和网络。"))),
        };
        let mut state = self.lock()?;
        if *cancel.borrow() {
            return Err(cancelled());
        }
        state.pending.remove(&provider);
        state.catalogs.remove(&provider);
        let models = result?;
        let mut prefs = self.prefs()?;
        if prefs.linked.insert(provider) {
            self.persist(&prefs)?;
        }
        state.catalogs.insert(provider, models);
        Ok(state.view(prefs))
    }

    pub(crate) fn selected(&self) -> AppResult<Option<Choice>> {
        let state = self.lock()?;
        let prefs = self.prefs()?;
        if let Some(choice) = &prefs.active {
            if !prefs.linked.contains(&choice.provider) {
                return Err(AppError::creds("写作账号已断开，请前往模型中心重新连接，或手动切回 API 配置。"));
            }
            // Refreshing the model center must not interrupt an active writing job.
            if state.pending.get(&choice.provider).is_some_and(|(mode, _)| *mode != Login::Check) {
                return Err(busy());
            }
        }
        Ok(prefs.active)
    }

    pub(crate) async fn generate(&self, choice: &Choice, prompt: &str) -> AppResult<String> {
        if prompt.len() > 1024 * 1024 {
            return Err(AppError::invalid("写作输入超过 1 MiB，请分段后重试。"));
        }
        let mut stop = self.changed.subscribe();
        let work = async {
            let _permit = self.slots.acquire().await.map_err(|_| cancelled())?;
            if self.selected()?.as_ref() != Some(choice) {
                return Err(cancelled());
            }
            let mut client = (self.open)(&self.root, choice.provider, false)?;
            let result = match choice.provider {
                Provider::Chatgpt => codex::write(&mut client, &choice.model, prompt).await,
                Provider::Google => google::write(&mut client, &choice.model, prompt).await,
            };
            if self.selected()?.as_ref() != Some(choice) {
                return Err(cancelled());
            }
            result
        };
        tokio::select! {
            biased;
            _=stop.changed()=>Err(cancelled()),
            value=tokio::time::timeout(Duration::from_secs(600),work)=>
                value.unwrap_or_else(|_|Err(AppError::llm("账号写作已超时，未切换到 API。"))),
        }
    }
}
