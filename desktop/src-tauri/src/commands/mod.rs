//! Tauri IPC 命令路由层入口 —— 按「小说与设定域」与「剧本声画与导出域」拆分，保持单文件精简。

pub mod audiobook_assets_cmds;
pub mod audiobook_cmds;
pub mod breeze_cmds;
pub mod campaign_cmds;
pub mod drama_cmds;
pub mod happyshrimp_cmds;
pub mod post_cmds;
mod file_worker;
pub mod ip_vault_cmds;
pub mod model_registry_cmds;
pub mod music_cmds;
pub mod novel_cmds;
pub mod premise_cmds;
pub mod short_film_cmds;
pub mod short_film_prod_cmds;
pub mod skills_cmds;
pub mod writing_account_cmds;

pub mod film_delivery_cmds;
