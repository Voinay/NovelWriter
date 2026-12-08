//! 无头批处理测试执行入口 —— 直接调用桌面端真实 Rust 引擎生成整季小说、全套短剧资产与双轨导出。
//!
//! 用法：`cargo run --bin studio_batch -- <slug> <prompt_file> [num_chapters]`
//! 100% 走与 Tauri GUI 相同的 `express_create`、`compile_full_drama_pack`、`export_general_standard_pack`、`export_ai_canvas_bundle`。

use std::env;
use std::fs;

use novelwriter_studio_lib::drama::shotlist_compiler::{compile_full_drama_pack, ScriptCompileConfig};
use novelwriter_studio_lib::files::general_export::{
    export_general_standard_pack, GeneralExportOptions,
};
use novelwriter_studio_lib::files::project_archive::export_ai_canvas_bundle;
use novelwriter_studio_lib::novel::presets::CreationProfile;
use novelwriter_studio_lib::novel::storage::list_chapter_numbers;
use novelwriter_studio_lib::novel::writer::{continue_or_pivot, express_create};
use novelwriter_studio_lib::security::config::discover_workspace_root;
use novelwriter_studio_lib::security::path_policy::resolve_project_dir;

#[tokio::main]
async fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 3 {
        eprintln!("用法: studio_batch <slug> <prompt_file> [num_chapters]");
        std::process::exit(2);
    }
    let slug = args[1].trim();
    let prompt_path = args[2].trim();
    let num_chapters: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(10);

    let raw_idea = fs::read_to_string(prompt_path).expect("无法读取设定提示词文件");
    let root = discover_workspace_root();
    println!("🚀 [1/4] 工作区根目录: {}", root.display());

    let profile = CreationProfile {
        genre_id: "urban_folklore".into(),
        genre_label: "国风志怪·器物奇谭 × 打怪升级换地图 × 悬疑轻喜".into(),
        orientation: "ai_visual".into(),
        perspective: "third".into(),
        target_chapter_words: 2600,
        pacing_density: "fast".into(),
        humor_weight: "witty".into(),
        scene_convergence: false,
        content_language: "zh-CN".into(),
    };

    let proj_dir = resolve_project_dir(&root, slug, false).expect("非法项目 slug");
    let existing = list_chapter_numbers(&proj_dir);
    if existing.is_empty() {
        println!("✍️ [2/4] 正在从零创作《{slug}》共 {num_chapters} 章连载正文（含每 3 章滚动升级账本与专职场记）...");
        match express_create(None, &root, slug, &raw_idea, num_chapters, profile).await {
            Ok(detail) => {
                println!(
                    "✅ 小说生成完毕：《{}》共 {} 章，总字数 {} 字",
                    detail.overview.series_title,
                    detail.overview.chapter_count,
                    detail.overview.total_chars
                );
            }
            Err(e) => {
                eprintln!("❌ 小说生成失败 [{}]: {}", e.code.as_str(), e.message);
                std::process::exit(1);
            }
        }
    } else if (existing.len() as u32) < num_chapters {
        while (list_chapter_numbers(&proj_dir).len() as u32) < num_chapters {
            let cur = list_chapter_numbers(&proj_dir).len() as u32;
            let batch = (num_chapters - cur).min(5);
            println!("🔄 检测到已有 {cur} 章，正在续写后续 {batch} 章直至满 {num_chapters} 章...");
            if let Err(e) = continue_or_pivot(None, &root, slug, "continue", batch, "严格按原总纲推进换地图升级与终局反转", Some(2600)).await {
                eprintln!("❌ 续写失败 [{}]: {}", e.code.as_str(), e.message);
                std::process::exit(1);
            }
        }
    } else {
        println!("ℹ️ 检测到已有 {} 章正文，跳过正文重写，直接进入短剧全套编译...", existing.len());
    }

    println!("🎬 [3/4] 正在编译全 {num_chapters} 集音画同步剧本、分镜（<=9参考锁）、器物定妆、音色与后期 BGM 卡点单...");
    let cfg = ScriptCompileConfig {
        chapter_nums: (1..=num_chapters).collect(),
        target_episode_sec: 120,
        block_duration_sec: 15,
        aspect_ratio: "9:16".into(),
        max_line_chars: 18,
        no_sub_no_bgm_lock: true,
        silence_lock: true,
        dialogue_mode: "audio_video_sync".into(),
        target_video_model: "minimax_h3".into(),
    };
    match compile_full_drama_pack(None, &root, slug, Some(cfg)).await {
        Ok(detail) => {
            let char_n = detail.styled_assets["character_sheets"].as_array().map(|a| a.len()).unwrap_or(0);
            let scene_n = detail.styled_assets["scene_sheets"].as_array().map(|a| a.len()).unwrap_or(0);
            let prop_n = detail.styled_assets["prop_sheets"].as_array().map(|a| a.len()).unwrap_or(0);
            println!("✅ 短剧四大件就绪：人物 {char_n} 位 · 奇观场景 {scene_n} 处 · 独立器物法器 {prop_n} 件");
        }
        Err(e) => {
            eprintln!("❌ 短剧编译失败 [{}]: {}", e.code.as_str(), e.message);
            std::process::exit(1);
        }
    }

    println!("📦 [4/4] 正在导出「通用对比创作包」与「AI-Canvas 一键归档包 (.aicanvas)」...");
    let gen_rec = export_general_standard_pack(&root, slug, GeneralExportOptions::default())
        .expect("导出通用包失败");
    let ai_rec = export_ai_canvas_bundle(&root, slug, None).expect("导出 .aicanvas 失败");
    println!(
        "🎉 全套交付完成！\n  - 通用对比目录: {} ({} 个文件)\n  - AI-Canvas 包: {} ({} 项资产, {} 集预连画布)",
        gen_rec.output_dir, gen_rec.exported_files_count, ai_rec.aicanvas_path, ai_rec.asset_count, ai_rec.episode_count
    );
}
