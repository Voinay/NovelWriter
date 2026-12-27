//! 写作账号模式。只保存提供方和模型选择，授权令牌始终由官方 CLI 管理。

mod codex;
mod google;
mod native;
mod process;
mod rpc;
mod runtime;

pub(crate) use runtime::{install, installed, Request, Runtime, View};

#[derive(Clone, Copy, PartialEq)]
enum Login {
    Check,
    Connect,
    Renew,
}

use crate::response::{AppError, AppResult};
use serde::{Deserialize, Serialize};

/// 仅允许通过固定的两款原生程序进行账号认证。
#[derive(Clone, Copy, Debug, Hash, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Provider {
    Chatgpt,
    Google,
}

impl Provider {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Chatgpt => "Codex App Server",
            Self::Google => "Antigravity CLI (agy)",
        }
    }
}

#[derive(Clone, Debug, Serialize)]
struct Model {
    id: String,
    name: String,
}

fn model_error() -> AppError {
    AppError::invalid("所选模型不可用，请刷新账号模型列表后重新选择。")
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id.trim() == id
        && !id.contains("..")
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.:-/ ()+".contains(&b))
}

fn add_model(models: &mut Vec<Model>, id: &str, name: Option<&str>) -> AppResult<()> {
    if !valid_id(id) || models.len() >= 256 {
        return Err(model_error());
    }
    let name =
        name.filter(|n| !n.trim().is_empty() && n.len() <= 160 && !n.chars().any(char::is_control)).unwrap_or(id);
    if !models.iter().any(|m| m.id == id) {
        models.push(Model { id: id.to_owned(), name: name.to_owned() });
    }
    Ok(())
}

#[cfg(test)]
mod fixtures;
#[cfg(test)]
mod tests;
