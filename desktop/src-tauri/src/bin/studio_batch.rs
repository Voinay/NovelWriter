//! 无头批处理测试执行入口 —— 直接调用桌面端真实 Rust 引擎生成整季小说、全套短剧资产与双轨导出。
//!
//! 用法：`cargo run --bin studio_batch -- <slug> <prompt_file> [num_chapters]`
//! 100% 走与 Tauri GUI 相同的 `express_create`、`compile_full_drama_pack`、`export_general_standard_pack`、`export_ai_canvas_bundle`。

use std::env;
use std::fs;

use novelwriter_studio_lib::drama::archivist::sync_single_chapter_archivist;
use novelwriter_studio_lib::drama::shotlist_compiler::{
    compile_full_drama_pack, recompile_single_episode, ScriptCompileConfig,
};
use novelwriter_studio_lib::novel::llm::LLMClient;
use novelwriter_studio_lib::novel::storage::collect_chapter_titles;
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
    let export_only = args.iter().any(|a| a == "--export-only");
    if export_only {
        let root = discover_workspace_root();
        let opts = novelwriter_studio_lib::files::archive_nodes::AiCanvasExportOptions {
            native_project: args.iter().any(|a| a == "--native-project"),
            ..Default::default()
        };
        let ai_rec = export_ai_canvas_bundle(&root, slug, Some(opts)).unwrap_or_else(|e| {
            eprintln!("AI Canvas 导出失败：{}", e.message);
            std::process::exit(1)
        });
        if args.iter().any(|a| a == "--json") {
            println!("{}", serde_json::to_string(&ai_rec).expect("无法序列化导出回执"));
            return;
        }
        if let Some(path) = &ai_rec.native_project_path {
            println!("原生工程入口 {path}");
        }
        println!(
            "✅ AI-Canvas v4 导出成功: {} ({} 项资产, {} 集预连画布)",
            ai_rec.aicanvas_path, ai_rec.asset_count, ai_rec.episode_count
        );
        return;
    }
    let exact = args.iter().any(|a| a == "--duration-exact");
    let ceiling = args.iter().any(|a| a == "--duration-ceiling");
    let target = args.iter().position(|a| a == "--target-sec");
    let seconds = target.and_then(|i| args.get(i+1)).and_then(|v| v.parse::<u32>().ok());
    let target_sec = seconds.unwrap_or(0);
    if (target.is_some() && seconds.is_none()) || (exact && ceiling) || ((exact || ceiling) && target_sec == 0) {
        eprintln!("--target-sec 需填整数秒。--duration-exact 和 --duration-ceiling 互斥且要求正秒数。");
        std::process::exit(2);
    }
    let prompt_path = args[2].trim();
    let num_chapters: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(10);
    let novel_only = args.iter().any(|a| a == "--novel-only");
    let no_aicanvas = args.iter().any(|a| a == "--no-aicanvas");
    let planned_total: u32 = args.windows(2).find(|w| w[0] == "--planned-total").and_then(|w| w[1].parse().ok()).unwrap_or(0);
    let target_words: u32 = args.windows(2).find(|w| w[0] == "--words").and_then(|w| w[1].parse().ok()).unwrap_or(2400);

    if let Some(ep_str) = args.windows(2).find(|w| w[0] == "--recompile-ep").map(|w| w[1].clone()) {
        let ep_num: u32 = ep_str.parse().expect("非法的集数");
        let root = discover_workspace_root();
        let proj_dir = resolve_project_dir(&root, slug, true).expect("找不到项目目录");
        if let Err(e) = novelwriter_studio_lib::novel::workspace_descriptor::ensure_workspace_action(&proj_dir, "compile_drama") {
            eprintln!("❌ 当前项目工作区禁止编译 [{}]: {}", e.code.as_str(), e.message);
            std::process::exit(1);
        }
        let ch_txt = fs::read_to_string(proj_dir.join("chapters").join(format!("ch_{ep_num:03}.md"))).expect("找不到章节原文");
        let ch_title = collect_chapter_titles(&proj_dir).get(&ep_num).cloned().unwrap_or_else(|| format!("第{ep_num}章"));
        let model = args.windows(2).find(|w| w[0] == "--model").map(|w| w[1].clone()).unwrap_or_else(|| "minimax_h3".into());
        if args.iter().any(|a|a=="--screenplay-first") && model!="minimax_h3" {
            eprintln!("--screenplay-first 目前只支持 minimax_h3");
            std::process::exit(2);
        }
        let skip_archivist = args.iter().any(|a| a == "--skip-archivist");
        let client = LLMClient::new(&root, Some(proj_dir.join("logs")));
        if skip_archivist {
            println!("⏭️ [1/2] 已指定 --skip-archivist，复用现有 archivist_ledger.json...");
        } else {
            println!("🧭 [1/2] 正在用 v2.1 场记刷新第 {ep_num} 章《{ch_title}》剧情锚点与武器/道具持有状态...");
            if let Err(e) = sync_single_chapter_archivist(&client, &proj_dir, ep_num, &ch_title, &ch_txt).await {
                eprintln!("❌ 场记刷新失败 [{}]: {}", e.code.as_str(), e.message);
                std::process::exit(1);
            }
        }
        println!("🎬 [2/2] 正在重编 EP{ep_num:03}（目标模型: {model}）...");
        let cfg = ScriptCompileConfig {
            adaptation_goal: None,
            screenplay_first: args.iter().any(|a| a == "--screenplay-first"),
            action_timing: args.iter().any(|a| a == "--action-timing"),
            screenplay_v2: args.iter().any(|a| a == "--screenplay-v2"),
            disable_auto_repair: args.iter().any(|a| a == "--no-auto-repair"),
            force_full_recompile: args.iter().any(|a| a == "--force-full"),
            chapter_nums: vec![ep_num], target_episode_sec: target_sec, block_duration_sec: 15,
            duration_exact: exact,
            duration_ceiling: ceiling,
            aspect_ratio: "9:16".into(), max_line_chars: 18, no_sub_no_bgm_lock: true,
            silence_lock: true, dialogue_mode: "audio_video_sync".into(), target_video_model: model,
        };
        match recompile_single_episode(None, &root, slug, ep_num, Some(cfg)).await {
            Ok(_) => { println!("✅ EP{ep_num:03} 重编完成！"); return; }
            Err(e) => { eprintln!("❌ EP{ep_num:03} 重编失败 [{}]: {}", e.code.as_str(), e.message); std::process::exit(1); }
        }
    }

    let raw_idea = fs::read_to_string(prompt_path).expect("无法读取设定提示词文件");
    let root = discover_workspace_root();
    println!("🚀 [1/4] 工作区根目录: {}", root.display());

    let ending_mode = args.windows(2).find(|w| w[0] == "--ending-mode").map(|w| w[1].clone()).unwrap_or_else(|| if planned_total > 0 { "season_stinger".into() } else { "ongoing".into() });
    let profile = CreationProfile {
        genre_id: "auto".into(),
        genre_label: "✨ 智能匹配（按灵感自动定题材）".into(),
        orientation: "ai_visual".into(),
        perspective: "third".into(),
        target_chapter_words: target_words,
        pacing_density: "fast".into(),
        humor_weight: "witty".into(),
        scene_convergence: false,
        content_language: "zh-CN".into(),
        planned_total_chapters: planned_total,
        ending_mode,
        ..Default::default()
    };

    let proj_dir = resolve_project_dir(&root, slug, false).expect("非法项目 slug");
    let existing = list_chapter_numbers(&proj_dir);
    if existing.is_empty() {
        let pilot_n = num_chapters.min(5);
        println!("✍️ [2/4] 正在从零创作《{slug}》首轮 {pilot_n} 章（目标共 {num_chapters} 章，计划完结 {planned_total} 章）...");
        match express_create(None, &root, slug, &raw_idea, pilot_n, profile).await {
            Ok(detail) => {
                println!(
                    "✅ 首轮完成：《{}》共 {} 章，总字数 {} 字",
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
    }
    while (list_chapter_numbers(&proj_dir).len() as u32) < num_chapters {
        let cur = list_chapter_numbers(&proj_dir).len() as u32;
        let batch = (num_chapters - cur).min(5);
        println!("🔄 检测到已有 {cur} 章，正在续写第 {}～{} 章（直至满 {num_chapters} 章）...", cur + 1, cur + batch);
        let brief = if planned_total > 0 && cur + batch >= planned_total {
            format!("承接前文硬账本与三层伏笔，推高本季终局高潮与终极认知反转、完整回收本季主线与人物情感弧光；在第 {planned_total} 章完成 95% 彻底闭环（温情新常态）+ 最后 120~200 字美剧式第二季硬彩蛋（引入神秘新角色、未知新物件或更大世界观信号）！")
        } else {
            "承接前文硬账本与未填伏笔，继续推进新奇观现场的单元人情反转（让尚未高光亮相的奇异伙伴破次元大放异彩）、深化双女主日常化学反应与神秘幕后暗线，每章必有活人阻力与价值翻转！".into()
        };
        if let Err(e) = continue_or_pivot(None, &root, slug, "continue", batch, &brief, Some(target_words)).await {
            eprintln!("❌ 续写失败 [{}]: {}", e.code.as_str(), e.message);
            std::process::exit(1);
        }
    }

    if novel_only {
        println!("🎉 仅写小说模式已完成（共 {num_chapters} 章，计划完结章数：{planned_total}）！");
        return;
    }

    println!("🎬 [3/4] 正在编译全 {num_chapters} 集音画同步剧本、分镜（<=9参考锁）、器物定妆、音色与后期 BGM 卡点单...");
    let cfg = ScriptCompileConfig {
            adaptation_goal: None,
        screenplay_first: args.iter().any(|a| a == "--screenplay-first"),
        action_timing: args.iter().any(|a| a == "--action-timing"),
        screenplay_v2: args.iter().any(|a| a == "--screenplay-v2"),
        disable_auto_repair: args.iter().any(|a| a == "--no-auto-repair"),
        force_full_recompile: args.iter().any(|a| a == "--force-full"),
        chapter_nums: (1..=num_chapters).collect(),
        target_episode_sec: target_sec,
        duration_exact: exact,
        duration_ceiling: ceiling,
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

    if no_aicanvas {
        println!("📦 [4/4] 正在导出「通用对比创作包」（RenderLab 直接热同步读取 drama/，跳过 AI-Canvas 导出）...");
        let gen_rec = export_general_standard_pack(&root, slug, GeneralExportOptions::default())
            .expect("导出通用包失败");
        println!("🎉 RenderLab 资产与分镜编译交付完成！\n  - 通用对比目录: {} ({} 个文件)", gen_rec.output_dir, gen_rec.exported_files_count);
        return;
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
