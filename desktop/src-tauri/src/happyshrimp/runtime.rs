//! HappyShrimp 桌面端有状态运行时：协调登录会话、取消信号、脱敏状态视图与按站点刷新锁。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use tokio::sync::{watch, Mutex as AsyncMutex};
use tokio::time::Duration;

use crate::happyshrimp::api::{fetch_credits_balance, fetch_membership_limits, list_models};
use crate::happyshrimp::client::HappyShrimpClient;
use crate::happyshrimp::pkce_loopback::{
    build_authorize_url, generate_pkce_params, open_system_browser, LoopbackAuthServer,
    DEFAULT_LOGIN_TIMEOUT_SECS,
};
use crate::happyshrimp::secret_store::{OsSecretStore, SecretStore};
use crate::happyshrimp::{
    hs_error, HappyShrimpErrorKind, HappyShrimpRegion, HappyShrimpStatusView,
};
use crate::response::AppResult;

static RUNTIME: OnceLock<Arc<HappyShrimpRuntime>> = OnceLock::new();

struct PendingLogin {
    auth_url: String,
    cancel_tx: watch::Sender<bool>,
}

/// 进程级 HappyShrimp 运行时（在 `lib.rs::setup` 注入 `app_local_data_dir()/happyshrimp`）。
pub struct HappyShrimpRuntime {
    store: Arc<dyn SecretStore>,
    pending: StdMutex<HashMap<HappyShrimpRegion, PendingLogin>>,
    refresh_locks: HashMap<HappyShrimpRegion, Arc<AsyncMutex<()>>>,
}

impl HappyShrimpRuntime {
    pub fn new(store: Arc<dyn SecretStore>) -> Self {
        let mut refresh_locks = HashMap::new();
        refresh_locks.insert(HappyShrimpRegion::Cn, Arc::new(AsyncMutex::new(())));
        refresh_locks.insert(HappyShrimpRegion::Global, Arc::new(AsyncMutex::new(())));
        Self {
            store,
            pending: StdMutex::new(HashMap::new()),
            refresh_locks,
        }
    }

    /// 构造指定站点的网关客户端。
    pub fn client_for(&self, region: HappyShrimpRegion, workspace_root: &Path) -> HappyShrimpClient {
        let lock = self
            .refresh_locks
            .get(&region)
            .cloned()
            .unwrap_or_else(|| Arc::new(AsyncMutex::new(())));
        HappyShrimpClient::new(region.site(), Arc::clone(&self.store), workspace_root.to_path_buf(), lock)
    }

    /// 解析默认区域（若未指定则沿用上次登录区域，默认国内站 `cn`）。
    pub fn resolve_region(&self, requested: Option<HappyShrimpRegion>) -> HappyShrimpRegion {
        if let Some(r) = requested {
            return r;
        }
        self.store
            .load()
            .ok()
            .and_then(|s| s.active_region)
            .unwrap_or(HappyShrimpRegion::Cn)
    }

    /// 读取指定站点的脱敏登录状态、会员权益、积分余额与可用模型（免费接口，不扣积分）。
    pub async fn status(
        &self,
        workspace_root: &Path,
        requested_region: Option<HappyShrimpRegion>,
        refresh_remote: bool,
    ) -> AppResult<HappyShrimpStatusView> {
        let region = self.resolve_region(requested_region);
        let site = region.site();
        let active_region = self.store.load().ok().and_then(|s| s.active_region);
        let (pending_login, pending_auth_url) = self
            .pending
            .lock()
            .ok()
            .and_then(|map| map.get(&region).map(|p| (true, Some(p.auth_url.clone()))))
            .unwrap_or((false, None));

        let stored = self.store.read_region(region)?;
        let Some(_cred) = stored else {
            return Ok(HappyShrimpStatusView {
                region,
                active_region,
                signed_in: false,
                pending_login,
                pending_auth_url,
                web_origin: site.web_origin,
                profile: None,
                limits: None,
                credits_balance: None,
                models: Vec::new(),
                storage_backend: self.store.backend_label().into(),
                notice: None,
            });
        };

        if !refresh_remote {
            return Ok(HappyShrimpStatusView {
                region,
                active_region,
                signed_in: true,
                pending_login,
                pending_auth_url,
                web_origin: site.web_origin,
                profile: Some(crate::happyshrimp::HappyShrimpProfile {
                    id: _cred.user_id.clone(),
                    app_id: _cred.app_id.clone(),
                    nickname: if _cred.nickname.is_empty() {
                        _cred.user_id.clone()
                    } else {
                        _cred.nickname.clone()
                    },
                }),
                limits: None,
                credits_balance: None,
                models: Vec::new(),
                storage_backend: self.store.backend_label().into(),
                notice: None,
            });
        }

        let client = self.client_for(region, workspace_root);
        let profile = match client.fetch_profile().await {
            Ok(p) => p,
            Err(err) => {
                let signed_in = self.store.read_region(region).ok().flatten().is_some();
                return Ok(HappyShrimpStatusView {
                    region,
                    active_region,
                    signed_in,
                    pending_login,
                    pending_auth_url,
                    web_origin: site.web_origin,
                    profile: None,
                    limits: None,
                    credits_balance: None,
                    models: Vec::new(),
                    storage_backend: self.store.backend_label().into(),
                    notice: Some(err.message),
                });
            }
        };

        let limits = fetch_membership_limits(&client).await.ok();
        let credits_balance = fetch_credits_balance(&client).await.ok();
        let models = if limits.as_ref().is_some_and(|l| l.cli_generation_allowed) {
            list_models(&client, true).await.unwrap_or_default()
        } else {
            Vec::new()
        };
        let notice = if limits.as_ref().is_some_and(|l| !l.cli_generation_allowed) {
            Some(format!(
                "当前为 FREE 方案，需在 {} 升级 Standard 或 Pro 会员后才能通过桌面端生成或下载音乐。",
                site.web_origin
            ))
        } else {
            None
        };

        Ok(HappyShrimpStatusView {
            region,
            active_region: self.store.load().ok().and_then(|s| s.active_region),
            signed_in: true,
            pending_login,
            pending_auth_url,
            web_origin: site.web_origin,
            profile: Some(profile),
            limits,
            credits_balance,
            models,
            storage_backend: self.store.backend_label().into(),
            notice,
        })
    }

    /// 发起完整浏览器 PKCE 回环登录：启动回环 -> 回调发出 URL -> 打开系统浏览器 -> 等待授权码 -> 换令牌 -> 刷新状态。
    pub async fn login<F>(
        &self,
        workspace_root: &Path,
        region: HappyShrimpRegion,
        on_auth_url: F,
    ) -> AppResult<HappyShrimpStatusView>
    where
        F: FnOnce(&str),
    {
        self.cancel_login(region);

        let pkce = generate_pkce_params();
        let server = LoopbackAuthServer::bind(pkce.state.clone()).await?;
        let site = region.site();
        let auth_url = build_authorize_url(&site, &pkce, &server.redirect_uri);
        let (cancel_tx, cancel_rx) = watch::channel(false);

        {
            let mut map = self
                .pending
                .lock()
                .map_err(|_| hs_error(HappyShrimpErrorKind::NetworkOrService, "登录状态锁不可用"))?;
            map.insert(
                region,
                PendingLogin {
                    auth_url: auth_url.clone(),
                    cancel_tx,
                },
            );
        }

        on_auth_url(&auth_url);
        let browser_err = open_system_browser(&auth_url).err();
        let code_res = server
            .wait_for_code(Duration::from_secs(DEFAULT_LOGIN_TIMEOUT_SECS), cancel_rx)
            .await;

        if let Ok(mut map) = self.pending.lock() {
            map.remove(&region);
        }

        let code = match code_res {
            Ok(c) => c,
            Err(err) => {
                if let Some(b_err) = browser_err {
                    return Err(hs_error(
                        HappyShrimpErrorKind::LoginTimeout,
                        format!("{}（{}）", err.message, b_err.message),
                    ));
                }
                return Err(err);
            }
        };

        let client = self.client_for(region, workspace_root);
        let _ = client.exchange_code(&code, &pkce.code_verifier).await?;
        self.status(workspace_root, Some(region), true).await
    }

    /// 取消指定站点正在等待中的浏览器登录会话。
    pub fn cancel_login(&self, region: HappyShrimpRegion) {
        if let Ok(mut map) = self.pending.lock() {
            if let Some(pending) = map.remove(&region) {
                let _ = pending.cancel_tx.send(true);
            }
        }
    }

    /// 退出指定站点登录并清空本地系统安全存储中的令牌。
    pub async fn logout(
        &self,
        workspace_root: &Path,
        region: HappyShrimpRegion,
        all_devices: bool,
    ) -> AppResult<HappyShrimpStatusView> {
        self.cancel_login(region);
        let client = self.client_for(region, workspace_root);
        client.logout(all_devices).await?;
        self.status(workspace_root, Some(region), false).await
    }
}

/// 在桌面启动时初始化全局 HappyShrimp 运行时。
pub fn install(app_data_dir: PathBuf) {
    let store: Arc<dyn SecretStore> = Arc::new(OsSecretStore::new(app_data_dir));
    let _ = RUNTIME.set(Arc::new(HappyShrimpRuntime::new(store)));
}

/// 获取全局 HappyShrimp 运行时实例。
pub fn installed() -> Option<Arc<HappyShrimpRuntime>> {
    RUNTIME.get().cloned()
}
