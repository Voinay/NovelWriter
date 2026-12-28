//! 本机 stdio 桥的回环传输。令牌仅来自显式配对，绝不执行配置里的命令或暴露任意工具。
use super::*;
use base64::Engine;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpStream},
    time::Duration,
};

pub(super) struct Client {
    port: u16,
    token: String,
}

pub(super) trait Host {
    fn call(&mut self, name: &str, args: Value, context: Option<&Value>) -> AppResult<(Value, Value)>;
}

fn invalid() -> AppError {
    AppError::invalid("请复制 AI Canvas 的本机 stdio 客户端配置，再点击连接")
}
fn unavailable() -> AppError {
    AppError::io("本机 MCP 连接失败或响应不完整，请检查授权。写入状态不明时请先核对画布。")
}

impl Client {
    pub(super) fn parse(bytes: &[u8]) -> AppResult<Self> {
        let input: Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
        let server = &input["mcpServers"]["ai-canvas"];
        let token = server["env"]["AI_CANVAS_MCP_TOKEN"]
            .as_str()
            .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(invalid)?;
        let port = server["args"]
            .as_array()
            .and_then(|a| a.windows(2).find(|pair| pair[0] == "--port"))
            .and_then(|pair| pair[1].as_str())
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|p| *p >= 1024)
            .ok_or_else(invalid)?;
        Ok(Self { port, token: token.into() })
    }

    pub(super) fn pair() -> AppResult<Self> {
        #[cfg(target_os = "macos")]
        let mut cmd = std::process::Command::new("/usr/bin/pbpaste");
        #[cfg(target_os = "windows")]
        let mut cmd = {
            let mut c = std::process::Command::new("powershell.exe");
            c.args(["-NoProfile", "-NonInteractive", "-Command", "Get-Clipboard -Raw"]);
            c
        };
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let mut cmd = std::process::Command::new("wl-paste");
        use std::process::Stdio;
        let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|_| invalid())?;
        let mut bytes = vec![];
        let result = child.stdout.take().unwrap().take(65537).read_to_end(&mut bytes);
        if bytes.len() > 65536 || result.is_err() {
            let _ = child.kill();
        }
        let ok = child.wait().map_err(|_| invalid())?.success();
        if !ok || bytes.len() > 65536 {
            return Err(invalid());
        }
        Self::parse(&bytes)
    }

    fn request(&self, envelope: Value) -> AppResult<Value> {
        let id = uuid::Uuid::new_v4().to_string();
        let mut bytes =
            serde_json::to_vec(&json!({"version":1,"id":id,"token":self.token,"method":"tools/call",
            "params":{"name":"tools_call","arguments":envelope}}))
            .map_err(|_| invalid())?;
        bytes.push(b'\n');
        if bytes.len() > 1024 * 1024 {
            return Err(AppError::invalid("剪辑计划超出 MCP 请求上限"));
        }
        let transfer = || -> std::io::Result<Vec<u8>> {
            let mut stream =
                TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, self.port).into(), Duration::from_secs(2))?;
            stream.set_read_timeout(Some(Duration::from_secs(30)))?;
            stream.set_write_timeout(Some(Duration::from_secs(5)))?;
            stream.write_all(&bytes)?;
            let mut buf = Vec::new();
            BufReader::new(stream).take(4 * 1024 * 1024 + 1).read_until(b'\n', &mut buf)?;
            Ok(buf)
        };
        let buf = transfer().map_err(|_| unavailable())?;
        if buf.last() != Some(&b'\n') {
            return Err(unavailable());
        }
        let mut reply: Value = serde_json::from_slice(&buf).map_err(|_| unavailable())?;
        if reply["version"] != 1 || reply["id"] != id || reply["ok"] != true {
            return Err(unavailable());
        }
        Ok(reply["result"].take())
    }
}

impl Host for Client {
    fn call(&mut self, name: &str, args: Value, ctx: Option<&Value>) -> AppResult<(Value, Value)> {
        match name {
            "video_editor_update" | "video_editor_export" if ctx.is_some_and(|c| c["kind"] == "canvas") => {}
            "video_media_extract_frames"
            | "video_editor_get"
            | "video_editor_list"
            | "video_media_probe"
            | "canvas_query"
            | "window_list"
            | "video_editor_export_status" => {}
            _ => return Err(AppError::invalid("非授权的剪辑操作")),
        }
        let mut env = json!({"name":name,"arguments":args,"schemaVersion":2});
        if let Some(c) = ctx {
            env["expectedContext"] = c.clone()
        }
        if name == "video_editor_export" {
            env["operationKey"] = args["requestKey"].clone()
        }
        let r = self.request(env)?;
        if r["isError"] == true {
            return Err(AppError::io(format!("AI Canvas 拒绝 {name}，请检查分集、素材、版本和剪辑窗口")));
        }
        let blocks = r["content"].as_array().filter(|b| !b.is_empty()).ok_or_else(unavailable)?;
        let decode = |v: &Value| serde_json::from_str::<Value>(v["text"].as_str().unwrap_or("")).ok();
        let context = if r["expectedContext"].is_object() {
            r["expectedContext"].clone()
        } else {
            decode(blocks.last().unwrap()).unwrap_or_default()["expectedContext"].clone()
        };
        let mut data = decode(&blocks[0]).ok_or_else(unavailable)?;
        if name == "video_media_extract_frames" {
            let mut frames = vec![];
            for block in blocks.iter().filter(|v| v["type"] == "image") {
                let raw = base64::engine::general_purpose::STANDARD
                    .decode(block["data"].as_str().ok_or_else(unavailable)?)
                    .map_err(|_| unavailable())?;
                let mut reader =
                    image::ImageReader::with_format(std::io::Cursor::new(raw), image::ImageFormat::Jpeg);
                let mut limits = image::Limits::default();
                limits.max_image_width = Some(1024);
                limits.max_image_height = Some(600);
                reader.limits(limits);
                let frame = reader.decode().map_err(|_| unavailable())?.into_luma8();
                frames.push(
                    image::imageops::resize(&frame, 40, 64, image::imageops::FilterType::Triangle).into_raw(),
                );
            }
            data["gray"] = json!(frames);
        }
        Ok((data, context))
    }
}
