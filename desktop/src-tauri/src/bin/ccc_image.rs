//! RenderLab 的标准输入桥。只允许固定 CCCAPI，输出 PNG 字节，无磁盘凭据。
use base64::{engine::general_purpose::STANDARD, Engine};
use novelwriter_studio_lib::render_core;
use serde::Deserialize;
use std::io::{Read, Write};

#[derive(Deserialize)]
struct Input {
    key: String,
    model: String,
    prompt: String,
    size: String,
    references: Vec<String>,
}

#[tokio::main]
async fn main() -> Result<(), String> {
    let input: Input = serde_json::from_reader(std::io::stdin().take(96 << 20)).map_err(|_| "输入无效")?;
    let refs =
        input.references.into_iter().map(|s| STANDARD.decode(s)).collect::<Result<Vec<_>, _>>().map_err(|_| "参考图无效")?;
    let bytes = render_core::generate(&input.key, &input.model, &input.prompt, &input.size, refs).await?;
    std::io::stdout().write_all(&bytes).map_err(|_| "返回结果失败".into())
}
