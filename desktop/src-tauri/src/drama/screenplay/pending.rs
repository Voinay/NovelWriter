//! 导演中止只保留编剧输入件和可选排演稿。显式续跑先验原稿、已存集、配置和内容指纹，失败不降级重写。
use super::*;
use crate::novel::storage::{atomic_write_json, read_json_opt};
use std::path::{Path, PathBuf};

fn path(dir: &Path, ep: u32) -> PathBuf {
    dir.join(format!("ep{ep:03}_director_pending.json"))
}

fn base(dir: &Path, ep: u32) -> AppResult<String> {
    let file = dir.join("drama_pack.json");
    if !file.try_exists().map_err(|e| AppError::io(e.to_string()))? {
        return Ok(String::new());
    }
    let pack =
        read_json_opt(&file).ok_or_else(|| AppError::invalid("已有分集包无法读取，未覆盖"))?;
    let episodes = pack["episodes"]
        .as_array()
        .ok_or_else(|| AppError::invalid("已有分集包缺集表"))?;
    Ok(episodes
        .iter()
        .find(|v| v["episode_num"] == ep)
        .map(|e| sha256_hex(&e.to_string()))
        .unwrap_or_default())
}

/// 仅用于一次显式的单集续跑，不进入项目配置。
#[derive(serde::Deserialize)]
pub(crate) struct Resume {
    pub(crate) token: String,
    pub(crate) accept: bool,
    #[serde(default)]
    pub(crate) low: bool,
}

fn checked(dir: &Path, ep: u32) -> AppResult<Value> {
    let p = path(dir, ep);
    let value =
        read_json_opt(&p).ok_or_else(|| AppError::invalid("未找到有效的导演断点，请刷新"))?;
    let v = &value["data"];
    if v["version"] != "director-pending/1"
        || v["ep"] != ep
        || value["token"] != sha256_hex(&v.to_string())
        || v["base"] != base(dir, ep)?
    {
        return Err(AppError::invalid("导演断点损坏或本集已更新，未调用模型"));
    }
    Ok(value)
}

/// 只向工作台提供摘要、参数和候选变化，不传递模型路由信息或剧本。
pub(crate) fn list(root: &Path, project: &Path) -> Value {
    let mut option = None;
    let dir = project.join("drama");
    let mut rows = vec![];
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return json!([]);
    };
    for item in entries.flatten() {
        let name = item.file_name();
        let Some(ep) = name
            .to_str()
            .and_then(|s| s.strip_prefix("ep"))
            .and_then(|s| s.strip_suffix("_director_pending.json"))
            .and_then(|s| s.parse::<u32>().ok())
        else {
            continue;
        };
        if item.path() != path(&dir, ep)
            || !project.join(format!("chapters/ch_{ep:03}.md")).is_file()
        {
            continue;
        }
        let Ok(value) = checked(&dir, ep) else {
            continue;
        };
        let d = &value["data"];
        let Some(beats) = d["writer"]["beats"].as_array() else {
            continue;
        };
        let Ok(config) = serde_json::from_value::<ScriptCompileConfig>(d["config"].clone()) else {
            continue;
        };
        let low = option.get_or_insert_with(|| {
            if crate::accounts::writing_model().is_some() { return false; }
            crate::security::config::resolve_slot_chain(root, "reasoning")
                .is_ok_and(|c| crate::novel::llm::director_budget::supports_low(&c))
        });
        rows.push(json!({
            "low":*low, "ep":ep, "token":value["token"], "config":config,
            "preview":d["preview"].as_str().unwrap_or_default(),
            "beats":beats.len(),"replace":d["base"]!=""
        }));
    }
    rows.sort_by_key(|r| r["ep"].as_u64());
    json!(rows)
}

/// 将模型调用所依赖的输入与当前集版本绑定，不保存秘密或完整请求。
pub(super) struct Attempt<'a> {
    dir: &'a Path,
    ep: u32,
    key: String,
    base: String,
    cfg: &'a ScriptCompileConfig,
}

impl<'a> Attempt<'a> {
    /// 绑定本次编译输入和已存集版本。
    pub(super) fn new(
        dir: &'a Path,
        ep: u32,
        input: &str,
        cfg: &'a ScriptCompileConfig,
        context: &[&str],
    ) -> AppResult<Self> {
        Ok(Self {
            dir,
            ep,
            key: sha256_hex(&json!([input, context]).to_string()),
            base: base(dir, ep)?,
            cfg,
        })
    }
    /// 仅恢复与本次选择、配置和输入一致的断点。
    pub(super) fn restore(&self, req: &Resume) -> AppResult<(Value, Option<Value>)> {
        let value = checked(self.dir, self.ep)?;
        let d = &value["data"];
        if (req.low && req.accept)
            || value["token"] != req.token
            || d["key"] != self.key
            || d["base"] != self.base
            || d["config"] != json!(self.cfg)
            || (req.accept && !d["proposal"].is_object())
        {
            return Err(AppError::invalid(
                "剧本输入、资产、模型配置或候选稿已变，未调用模型。请核对后重新编译",
            ));
        }
        Ok((
            d["writer"].clone(),
            req.accept.then(|| d["proposal"].clone()),
        ))
    }
    /// 只保存已通过编剧校验的回包，后续续跑仍须重新校验。
    pub(super) fn failure(
        &self,
        writer: &Value,
        proposal: Option<(Value, String)>,
        err: AppError,
    ) -> AppError {
        // 同一剧本重排再次失败时，保留此前已经验算过的本地候选。
        let saved = || {
            let old = checked(self.dir, self.ep).ok()?;
            let data = &old["data"];
            if data["key"] != self.key
                || data["writer"] != *writer
                || data["config"] != json!(self.cfg)
                || !data["proposal"].is_object()
            {
                return None;
            }
            Some((
                data["proposal"].clone(),
                data["preview"].as_str()?.to_owned(),
            ))
        };
        let (plan, preview) = proposal.or_else(saved).unwrap_or_default();
        let data = json!({"version":"director-pending/1","ep":self.ep,"base":self.base,"key":self.key,
          "config":self.cfg,"writer":writer,"proposal":plan,"preview":preview});
        let save = atomic_write_json(
            &path(self.dir, self.ep),
            &json!({"token":sha256_hex(&data.to_string()),"data":data}),
        );
        let status = match save {
            Ok(()) => "剧本已保存，可从导演阶段继续".to_owned(),
            Err(e) => format!("断点写入失败，无法续跑，{}", e.message),
        };
        AppError::llm(format!(
            "EP{:03} 导演中止。{status}。{}",
            self.ep, err.message
        ))
    }
}

/// 在正式包原子写入后清除本集旧断点。即使清理失败，版本校验仍会拒绝复用。
pub(in crate::drama) fn clear(dir: &Path, ep: u32) {
    let _ = std::fs::remove_file(path(dir, ep));
    // 只清理由本轮重审取代、且与正式包记录逐字节匹配的待审稿。
    let draft=dir.join(format!("ep{ep:03}_audit_pending_draft.json"));
    let Ok(bytes)=std::fs::read_to_string(&draft) else{return};
    let Some(pack)=read_json_opt(&dir.join("drama_pack.json")) else{return};
    let hash=sha256_hex(&bytes);
    if pack["episodes"].as_array().is_some_and(|a|a.iter().any(|e|
        e["episode_num"]==ep && e["upstream_review"]["status"]=="verified" &&
        e["upstream_review"]["draft_sha256"]==hash)){
        let _=std::fs::remove_file(draft);
    }
}
