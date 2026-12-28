//! CCCAPI 同步图片协议。桌面和 RenderLab CLI 共用，请求不可静默重试或降级为无参考生成。
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{ImageFormat, ImageReader, Limits};
use reqwest::{
    multipart::{Form, Part},
    Client,
};
use std::{io::Cursor, time::Duration};

pub const API: &str = "https://api.cccapi.cn/v1";
const LIMIT: usize = 16 * 1024 * 1024;

/// 真实解码并统一成 PNG，限制尺寸及解码资源，禁止靠后缀假装格式转换。
pub fn png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.is_empty() || bytes.len() > LIMIT {
        return Err("图片需在 1 B 到 16 MB 之间".into());
    }
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|_| "无法识别图片")?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 << 20);
    reader.limits(limits);
    let img = reader.decode().map_err(|_| "图片损坏或尺寸超限")?;
    let mut buf = Cursor::new(Vec::new());
    img.write_to(&mut buf, ImageFormat::Png).map_err(|_| "图片转换失败")?;
    if buf.position() > LIMIT as u64 {
        return Err("PNG 超过 16 MB".into());
    }
    Ok(buf.into_inner())
}

async fn limited(mut resp: reqwest::Response, max: usize) -> Result<Vec<u8>, String> {
    if !resp.status().is_success() {
        return Err(format!("图片服务返回 {}，请先核对任务，不自动重发", resp.status()));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|_| "图片结果下载中断")? {
        if buf.len() + chunk.len() > max {
            return Err("返回内容过大".into());
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

/// 调用单个固定渠道。密钥由宿主注入，不进入返回、日志、进程参数、磁盘任务或候选记录。
pub async fn generate(key: &str, model: &str, prompt: &str, size: &str, refs: Vec<Vec<u8>>) -> Result<Vec<u8>, String> {
    request(API, key, model, prompt, size, refs).await
}
async fn request(base: &str, key: &str, model: &str, prompt: &str, size: &str, refs: Vec<Vec<u8>>) -> Result<Vec<u8>, String> {
    if key.trim().is_empty()
        || model.trim().is_empty()
        || prompt.trim().is_empty()
        || refs.len() > 4
        || !matches!(size, "1024x1024" | "1024x1536" | "1536x1024")
    {
        return Err("请检查模型、提示词、画幅与参考图（最多 4 张）".into());
    }
    let client = Client::builder()
        .timeout(Duration::from_secs(210))
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .build()
        .map_err(|_| "初始化图片服务失败")?;
    let req = if refs.is_empty() {
        client
            .post(format!("{base}/images/generations"))
            .json(&serde_json::json!({"model":model,"prompt":prompt,"size":size,"n":1}))
    } else {
        let mut f = Form::new()
            .text("model", model.to_string())
            .text("prompt", prompt.to_string())
            .text("size", size.to_string())
            .text("n", "1");
        let name = if refs.len() == 1 { "image" } else { "image[]" };
        for (i, b) in refs.iter().enumerate() {
            f = f.part(
                name,
                Part::bytes(png(b)?).file_name(format!("ref-{i}.png")).mime_str("image/png").map_err(|_| "图片类型错误")?,
            );
        }
        client.post(format!("{base}/images/edits")).multipart(f)
    };
    let resp = req.bearer_auth(key.trim()).send().await.map_err(|_| "请求结果未知，请先核对渠道任务，未重试")?;
    let data: serde_json::Value = serde_json::from_slice(&limited(resp, 24 << 20).await?).map_err(|_| "未收到有效图片结果")?;
    let first = &data["data"][0];
    if let Some(s) = first["b64_json"].as_str() {
        return png(&STANDARD.decode(s).map_err(|_| "图片解码失败")?);
    }
    let url = first["url"].as_str().and_then(|s| reqwest::Url::parse(s).ok()).ok_or("未返回图片，请核对渠道记录")?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || !url.domain().is_some_and(|d| d == "cccapi.cn" || d.ends_with(".cccapi.cn"))
    {
        return Err("未获信任的外部图片地址，请从渠道取回图片后导入，勿重复提交".into());
    }
    let bytes = limited(client.get(url).send().await.map_err(|_| "结果下载失败，请从渠道取回")?, LIMIT).await?;
    png(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::TcpListener,
    };

    #[test]
    fn loopback_only() {
        let mut out = Cursor::new(vec![]);
        image::DynamicImage::new_rgb8(2, 2).write_to(&mut out, ImageFormat::Png).unwrap();
        let pic = out.into_inner();
        let rt = tokio::runtime::Runtime::new().unwrap();
        for n in 0..=2 {
            let server = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = format!("http://{}", server.local_addr().unwrap());
            let body = serde_json::json!({"data":[{"b64_json":STANDARD.encode(&pic)}]}).to_string();
            let thread = std::thread::spawn(move || {
                let (mut stream, _) = server.accept().unwrap();
                let mut data = vec![0; 12000];
                let mut len = 0;
                loop {
                    let k = stream.read(&mut data[len..]).unwrap();
                    assert_ne!(k, 0);
                    len += k;
                    let s = String::from_utf8_lossy(&data[..len]);
                    if let Some((head, _)) = s.split_once("\r\n\r\n") {
                        let bytes: usize =
                            head.lines().find_map(|l| l.strip_prefix("content-length: ")).unwrap().parse().unwrap();
                        if len >= head.len() + 4 + bytes {
                            break;
                        }
                    }
                }
                let req = String::from_utf8_lossy(&data[..len]);
                assert!(req.starts_with(if n == 0 { "POST /images/generations " } else { "POST /images/edits " }));
                if n > 0 {
                    assert!(req.contains(if n == 1 { "name=\"image\"" } else { "name=\"image[]\"" }));
                }
                write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}", body.len(), body).unwrap();
            });
            assert_eq!(rt.block_on(request(&addr, "fake", "test", "local", "1024x1024", vec![pic.clone(); n])).unwrap(), pic);
            thread.join().unwrap();
        }
    }
}
