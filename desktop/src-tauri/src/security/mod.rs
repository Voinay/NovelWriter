//! 安全与凭据子系统入口 —— 聚合调用方校验、路径沙箱、脱敏配置存储与兼容接口模型探测。

pub mod audio_config;
pub mod breeze_config;
pub mod config;
pub mod model_discovery;
pub mod model_registry;
pub mod model_registry_env;
pub mod music_config;
pub mod path_policy;
pub mod role_config;
pub(crate) mod thinking;
#[cfg(test)]
mod decision_tests;

#[cfg(test)]
mod thinking_tests;
