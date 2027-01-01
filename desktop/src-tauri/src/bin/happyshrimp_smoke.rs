//! HappyShrimp 官网账号接入端到端联调工具（100% 复用桌面端生产 Rust 认证、钥匙串与音乐生成模块）。
//!
//! 用法：
//! - `cargo run --bin happyshrimp_smoke -- login [cn|global]`（拉起系统浏览器 PKCE 回环登录，不扣积分）
//! - `cargo run --bin happyshrimp_smoke -- status [cn|global]`（查询账号、会员、积分与模型，不扣积分）
//! - `cargo run --bin happyshrimp_smoke -- quote [cn|global]`（测试歌曲免费报价，不扣积分）
//! - `cargo run --bin happyshrimp_smoke -- generate <slug> <max_credits> [cn|global]`（生成 1 首测试歌曲并下载到项目）
//!
//! 安全不变量：严禁打印任何 accessToken / refreshToken 或签名下载 URL。

use serde_json::json;
use std::env;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::time::{sleep, Duration};

use novelwriter_studio_lib::happyshrimp::api::{quote_generation, submit_generation};
use novelwriter_studio_lib::happyshrimp::runtime::HappyShrimpRuntime;
use novelwriter_studio_lib::happyshrimp::secret_store::{OsSecretStore, SecretStore};
use novelwriter_studio_lib::happyshrimp::tasks::{download_song_to_project, poll_generation};
use novelwriter_studio_lib::happyshrimp::{HappyShrimpMusicInput, HappyShrimpRegion};
use novelwriter_studio_lib::security::config::discover_workspace_root;

fn parse_region(raw: Option<&str>) -> HappyShrimpRegion {
    match raw.unwrap_or("cn").trim().to_ascii_lowercase().as_str() {
        "global" | "ai" => HappyShrimpRegion::Global,
        _ => HappyShrimpRegion::Cn,
    }
}

fn default_app_data_dir() -> PathBuf {
    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    #[cfg(target_os = "macos")]
    {
        home.join("Library/Application Support/com.novelwriter.studio/happyshrimp")
    }
    #[cfg(not(target_os = "macos"))]
    {
        home.join(".novelwriter-studio/happyshrimp")
    }
}

fn sample_test_input(region: HappyShrimpRegion) -> HappyShrimpMusicInput {
    HappyShrimpMusicInput {
        region,
        prompt: "雨后清晨的轻快纯音乐配乐，96 BPM。00:00-00:08 木吉他轻拨四小节引入，00:08-00:22 温暖钢琴接过主旋律并加入柔和弦乐铺底，结尾放慢渐弱只留木吉他清脆收尾，不要人声。".into(),
        instrumental: true,
        batch_size: Some(1),
        model: Some("happyshrimp-2.0".into()),
        title: Some("雨后清晨测试配乐".into()),
        style: Some("Acoustic Guitar, Warm Piano, Cinematic Underscore".into()),
        negative_tags: Some("heavy metal, vocals, distortion".into()),
        ..Default::default()
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();
    let cmd = args.get(1).map(String::as_str).unwrap_or("status");
    let root = discover_workspace_root();
    let store: Arc<dyn SecretStore> = Arc::new(OsSecretStore::new(default_app_data_dir()));
    let rt = HappyShrimpRuntime::new(store);

    match cmd {
        "login" => {
            let region = parse_region(args.get(2).map(String::as_str));
            let res = rt
                .login(&root, region, |url| {
                    println!("AUTH_URL={url}");
                    let _ = std::io::stdout().flush();
                })
                .await;
            match res {
                Ok(view) => println!("{}", serde_json::to_string_pretty(&view).unwrap()),
                Err(e) => {
                    eprintln!("LOGIN_ERROR [{}]: {}", e.code, e.message);
                    std::process::exit(1);
                }
            }
        }
        "status" => {
            let region = parse_region(args.get(2).map(String::as_str));
            match rt.status(&root, Some(region), true).await {
                Ok(view) => println!("{}", serde_json::to_string_pretty(&view).unwrap()),
                Err(e) => {
                    eprintln!("STATUS_ERROR [{}]: {}", e.code, e.message);
                    std::process::exit(1);
                }
            }
        }
        "quote" => {
            let region = parse_region(args.get(2).map(String::as_str));
            let client = rt.client_for(region, &root);
            let input = sample_test_input(region);
            match quote_generation(&client, &input).await {
                Ok(q) => println!("{}", serde_json::to_string_pretty(&q).unwrap()),
                Err(e) => {
                    eprintln!("QUOTE_ERROR [{}]: {}", e.code, e.message);
                    std::process::exit(1);
                }
            }
        }
        "generate" => {
            let slug = args.get(2).cloned().unwrap_or_else(|| "haunted_sleeper".into());
            let max_credits: f64 = args
                .get(3)
                .and_then(|s| s.parse().ok())
                .unwrap_or(-1.0);
            let region = parse_region(args.get(4).map(String::as_str));
            let client = rt.client_for(region, &root);
            let input = sample_test_input(region);

            let created = match submit_generation(&client, &input, max_credits).await {
                Ok(g) => g,
                Err(e) => {
                    eprintln!("GENERATE_ERROR [{}]: {}", e.code, e.message);
                    std::process::exit(1);
                }
            };
            println!(
                "SUBMITTED generationId={} status={} batchSize={}",
                created.generation_id, created.status, created.batch_size
            );
            let _ = std::io::stdout().flush();

            let mut final_gen = created.clone();
            for round in 1..=120 {
                sleep(Duration::from_secs(3)).await;
                match poll_generation(&client, &created.generation_id).await {
                    Ok(g) => {
                        println!(
                            "POLL[{round}] status={} songs={}",
                            g.status,
                            g.songs.iter().map(|s| format!("{}:{}", s.song_id, s.status)).collect::<Vec<_>>().join(",")
                        );
                        let _ = std::io::stdout().flush();
                        final_gen = g;
                        if final_gen.status != "PENDING" && final_gen.status != "RUNNING" {
                            break;
                        }
                    }
                    Err(e) => {
                        eprintln!("POLL_WARN[{round}]: {}", e.message);
                    }
                }
            }

            let Some(song) = final_gen.songs.iter().find(|s| s.status == "COMPLETED") else {
                eprintln!("NO_COMPLETED_SONG finalStatus={}", final_gen.status);
                std::process::exit(1);
            };
            let track = match download_song_to_project(
                &client,
                &root,
                &slug,
                "happyshrimp_smoke_test",
                "雨后清晨测试配乐",
                &song.song_id,
                "MP3",
                120,
            )
            .await
            {
                Ok(t) => t,
                Err(e) => {
                    eprintln!("DOWNLOAD_ERROR [{}]: {}", e.code, e.message);
                    std::process::exit(1);
                }
            };
            let summary = json!({
                "ok": true,
                "generationId": final_gen.generation_id,
                "status": final_gen.status,
                "songId": song.song_id,
                "durationMs": song.duration_ms,
                "modelVersion": song.model_version,
                "savedRelPath": track.rel_path,
                "fileName": track.file_name,
                "sizeBytes": track.size_bytes,
                "engineLabel": track.engine_label,
            });
            println!("{}", serde_json::to_string_pretty(&summary).unwrap());
        }
        _ => {
            eprintln!("未知命令: {cmd}（支持 login | status | quote | generate）");
            std::process::exit(2);
        }
    }
}
