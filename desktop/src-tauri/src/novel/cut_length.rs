//! 每集成片意图独立于文字篇幅、单次生成上限和素材长度。零秒统一表示按内容安排。
use serde::{Deserialize, Serialize};

/// 老配置的非零时长只作参考。新作品可明确上限或指定精确时长。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DurationMode {
    #[default]
    Reference,
    Ceiling,
    Exact,
}

/// 立项时保存的改编意图。它不改变原稿的字数、内容或章节划分。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CutLength {
    pub seconds: u32,
    pub mode: DurationMode,
}

impl CutLength {
    /// 自动安排没有隐含秒数，也不把来源材料的长度自动当成目标。
    pub fn brief(self) -> String {
        match (self.seconds, self.mode) {
            (0, _) => "全片自然时长，信息与表演完成即可结束。".into(),
            (n, DurationMode::Ceiling) => {
                format!("全片成片上限{n}秒。内容讲清可提前结束，禁止凑满。")
            }
            (n, DurationMode::Exact) => format!(
                "全片成片须正好{n}秒（{}毫秒），计入全部开场和收尾。",
                u64::from(n) * 1000
            ),
            (n, DurationMode::Reference) => format!("全片参考{n}秒。按内容取舍，不为凑秒数加戏。"),
        }
    }
}
