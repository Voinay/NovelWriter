//! 只认固定 CCCAPI 源。列表仅公开名称，用户选择完整版连接后才读取对应凭据，不复制配置。
use super::*;
use crate::security::model_registry::resolve_provider_creds_by_id;
use serde::Deserialize;

const STANDALONE: &str = "local-renderlab";

fn settings(work: &Path) -> Option<PathBuf> {
    let folder = work.parent()?.join("NovelWriter-RenderLab");
    trusted(&folder).ok()?;
    let path = folder.join(".renderlab_settings.json");
    let meta = fs::symlink_metadata(&path).ok()?;
    (meta.is_file() && meta.len() < 2 * 1024 * 1024).then_some(path)
}

pub(super) fn options(work: &Path) -> Vec<Value> {
    let mut providers = load_stored_registry(work)
        .providers
        .into_iter()
        .filter(|p| ccc(&p.base_url) && !p.api_key.is_empty())
        .map(|p| json!({"id":format!("studio-{}",p.id),"name":p.name}))
        .collect::<Vec<_>>();
    if settings(work).is_some() {
        providers.push(json!({"id":STANDALONE,"name":"使用本机 RenderLab 的 CCCAPI"}));
    }
    providers
}

#[derive(Deserialize)]
struct Standalone {
    image_providers: Vec<Channel>,
}
#[derive(Deserialize)]
struct Channel {
    base_url: String,
    adapter: String,
    api_key: String,
}

pub(super) fn key(work: &Path, id: &str) -> AppResult<String> {
    let bad = || AppError::invalid("请在模型中心配置 https://api.cccapi.cn/v1 的接入源");
    if let Some(id) = id.strip_prefix("studio-") {
        return resolve_provider_creds_by_id(work, id)
            .filter(|(_, url, k)| ccc(url) && !k.trim().is_empty())
            .map(|(_, _, key)| key)
            .ok_or_else(bad);
    }
    if id != STANDALONE {
        return Err(bad());
    }
    let settings: Standalone = serde_json::from_slice(&bytes(&settings(work).ok_or_else(bad)?)?).map_err(|_| bad())?;
    let mut iter = settings
        .image_providers
        .into_iter()
        .filter(|p| p.adapter == "openai_image" && ccc(&p.base_url) && !p.api_key.trim().is_empty());
    let first = iter.next().ok_or_else(bad)?;
    if iter.next().is_some() {
        return Err(AppError::invalid("完整版有多个 CCCAPI 账户，请在模型中心指定一个接入源"));
    }
    Ok(first.api_key)
}
