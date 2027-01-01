//! IP 独立故事 / 商业种草模式端到端无头测试入口。
//!
//! 用法：`cargo run --bin ip_story_smoke -- <input.json> [--with-drama]`
//! 100% 走与桌面端 GUI 完全相同的 `launch_ip_story_project`、`compile_full_drama_pack`、`export_ai_canvas_bundle`。

use std::env;
use std::fs;
use std::time::Instant;

use novelwriter_studio_lib::drama::ip_story::{launch_ip_story_project, LaunchIpStoryInput};
use novelwriter_studio_lib::drama::shotlist_compiler::{compile_full_drama_pack, ScriptCompileConfig};
use novelwriter_studio_lib::files::project_archive::export_ai_canvas_bundle;
use novelwriter_studio_lib::security::config::discover_workspace_root;

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("用法: ip_story_smoke <input.json> [--with-drama]");
        std::process::exit(2);
    }
    let with_drama = args.iter().any(|a| a == "--with-drama");
    let raw = fs::read_to_string(&args[1]).expect("无法读取输入 JSON");
    let input: LaunchIpStoryInput = serde_json::from_str(&raw).expect("输入 JSON 格式非法");
    let slug = input.slug.clone();
    let duration_sec = input.target_duration_sec;
    let root = discover_workspace_root();
    println!("🚀 [1/3] 工作区: {} | 项目: {slug} | IP: {}", root.display(), input.ip_id);

    let t0 = Instant::now();
    let detail = match launch_ip_story_project(None, &root, input).await {
        Ok(d) => d,
        Err(e) => {
            eprintln!("❌ IP 微故事生成失败 [{}]: {}", e.code.as_str(), e.message);
            std::process::exit(1);
        }
    };
    let char_n = detail.styled_assets["character_sheets"].as_array().map(|a| a.len()).unwrap_or(0);
    let prop_n = detail.styled_assets["prop_sheets"].as_array().map(|a| a.len()).unwrap_or(0);
    println!(
        "✅ [1/3] 微故事已生成（{:.1}s）：《{}》 | 正文字数 {} 字 | 锁定角色 {} 位 | 锁定主角商品 {} 件",
        t0.elapsed().as_secs_f64(),
        detail.overview.series_title,
        detail.overview.total_chars,
        char_n,
        prop_n
    );

    if !with_drama {
        return;
    }

    let t1 = Instant::now();
    let cfg = ScriptCompileConfig {
            adaptation_goal: None,
        screenplay_first: false,
        action_timing: false,
        screenplay_v2: false,
        disable_auto_repair: false,
        force_full_recompile: false,
        chapter_nums: vec![1],
        target_episode_sec: duration_sec,
        duration_ceiling: false,
        duration_exact: false,
        block_duration_sec: 15,
        aspect_ratio: "9:16".into(),
        max_line_chars: 18,
        no_sub_no_bgm_lock: true,
        silence_lock: true,
        dialogue_mode: "audio_video_sync".into(),
        target_video_model: "minimax_h3".into(),
    };
    match compile_full_drama_pack(None, &root, &slug, Some(cfg)).await {
        Ok(d) => {
            let c = d.styled_assets["character_sheets"].as_array().map(|a| a.len()).unwrap_or(0);
            let s = d.styled_assets["scene_sheets"].as_array().map(|a| a.len()).unwrap_or(0);
            let p = d.styled_assets["prop_sheets"].as_array().map(|a| a.len()).unwrap_or(0);
            let blocks = d.drama_pack.as_ref().and_then(|dp| dp["episodes"][0]["video_15s_blocks"].as_array()).map(|a| a.len()).unwrap_or(0);
            println!(
                "✅ [2/3] 短剧与分镜编译完毕（{:.1}s）：角色 {c} · 场景 {s} · 道具 {p} · 15s分镜 {blocks} 段",
                t1.elapsed().as_secs_f64()
            );
        }
        Err(e) => {
            eprintln!("❌ 短剧编译失败 [{}]: {}", e.code.as_str(), e.message);
            std::process::exit(1);
        }
    }

    match export_ai_canvas_bundle(&root, &slug, None) {
        Ok(rec) => println!(
            "📦 [3/3] AI-Canvas 归档导出完成：{} ({} 项资产, {} 集, {} bytes)",
            rec.aicanvas_path, rec.asset_count, rec.episode_count, rec.aicanvas_bytes
        ),
        Err(e) => {
            eprintln!("❌ AI-Canvas 导出失败 [{}]: {}", e.code.as_str(), e.message);
            std::process::exit(1);
        }
    }
}
