//! 短稿声音验收入口，默认只检查项目。只有 --design 会调用文字模型，任何参数都不提交音乐或视频。
use base64::{engine::general_purpose::STANDARD, Engine};
use novelwriter_studio_lib::{
    drama::{music_lyria_pack::import_project_music_file, music_versions, story_score},
    novel::{storage::read_json_opt, workspace_descriptor::ensure_workspace_action},
    response::{AppError, AppResult},
    security::{config::discover_workspace_root, path_policy::resolve_project_dir},
};
use serde_json::{json, Value};
use std::fs;

#[tokio::main]
async fn main() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match run(&args).await {
        Ok(row) => println!("{row}"),
        Err(e) => {
            eprintln!(
                "{}",
                json!({"ok":false,"error":e.message,"code":e.code.as_str()})
            );
            std::process::exit(1)
        }
    }
}

async fn run(args: &[String]) -> AppResult<Value> {
    let help = || {
        AppError::invalid(
            "story_sound_smoke <slug> [--dry-run | --design | --preview | --import-and-select <audio>]",
        )
    };
    let slug = args.first().ok_or_else(help)?;
    let root = discover_workspace_root();
    let dir = resolve_project_dir(&root, slug, true)?;
    ensure_workspace_action(&dir, "compile_drama")?;
    match args.get(1).map(String::as_str) {
        None | Some("--dry-run") if args.len() <= 2 => {
            story_score::validate_story(&root, slug)?;
            Ok(json!({"ok":true,"dryRun":true}))
        }
        Some("--preview") if args.len() == 2 => {
            let p = novelwriter_studio_lib::files::post::preview_story_sound(&root, slug)?;
            Ok(json!({"ok":true,"preview":p}))
        }
        Some("--design") if args.len() == 2 => {
            story_score::arrange_story(&root, slug).await?;
            Ok(json!({"ok":true,"generatedMedia":false}))
        }
        Some("--import-and-select") if args.len() == 3 => {
            let doc = read_json_opt(&dir.join("drama/music_pack.json"))
                .ok_or_else(|| AppError::invalid("配乐方案缺失"))?;
            story_score::validate_selection(&root, slug, &doc)?;
            let m = &doc["story_score"]["music"];
            let track = m["track_id"]
                .as_str()
                .ok_or_else(|| AppError::invalid("没有需要配乐的曲目"))?;
            let path = std::path::Path::new(&args[2]);
            if !path
                .symlink_metadata()
                .is_ok_and(|x| x.is_file() && x.len() > 0 && x.len() <= 50 * 1024 * 1024)
            {
                return Err(AppError::invalid("仅接受本地普通音频文件，限 50 MiB"));
            }
            let name = path.file_name().and_then(|x| x.to_str()).ok_or_else(help)?;
            if !matches!(
                path.extension().and_then(|x| x.to_str()),
                Some("wav" | "mp3" | "flac" | "ogg" | "m4a")
            ) {
                return Err(AppError::invalid("不支持的音频格式"));
            }
            let bytes = fs::read(path).map_err(|e| AppError::io(e.to_string()))?;
            let saved = import_project_music_file(
                &root,
                slug,
                track,
                m["title"].as_str().unwrap_or(track),
                name,
                &STANDARD.encode(bytes),
            )?;
            music_versions::choose(&root, slug, &saved.file_name, true)?;
            Ok(json!({"ok":true,"selected":saved.file_name,"bytes":saved.size_bytes}))
        }
        _ => Err(help()),
    }
}
