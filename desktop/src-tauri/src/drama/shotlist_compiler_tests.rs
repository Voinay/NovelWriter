//! 分镜编译器跨端兼容性回归。
use super::*;

#[test]
fn test_utf16_fingerprint_matches_aicanvas_v1_format() {
    let fp = aicanvas_episode_script_fingerprint("林响蹲在阶梯教室后门数地砖呢。");
    assert!(fp.starts_with("v1-f-"));
    let (s, e, q) = build_utf16_evidence("# EP001\n\n林响蹲在阶梯教室后门数地砖呢。");
    assert_eq!(e - s, q.encode_utf16().count());
}

/// 仅允许带哨兵的临时工作区与回环假服务。回放空导演、候选采纳及完整编译，不接触用户账户。
#[tokio::test]
#[ignore = "NW_OFFLINE_DIRECTION_ROOT 指向临时工作区，全部槽位必须指向同一本机假服务"]
async fn offline_director_resume() {
    let root = std::path::PathBuf::from(std::env::var("NW_OFFLINE_DIRECTION_ROOT").unwrap())
        .canonicalize()
        .unwrap();
    assert!(
        root.starts_with(std::env::temp_dir().canonicalize().unwrap())
            || root.starts_with(Path::new("/private/tmp"))
    );
    let port = fs::read_to_string(root.join(".fixture-port"))
        .unwrap()
        .parse::<u16>()
        .unwrap();
    for slot in ["reasoning", "fast", "prose", "asset_review", "decision"] {
        let chain = crate::security::config::resolve_slot_chain(&root, slot).unwrap();
        assert_eq!(chain.len(), 1);
        assert_eq!(chain[0].base_url, format!("http://127.0.0.1:{port}/v1"));
        assert_eq!(chain[0].api_key, "offline-fixture");
    }
    let slug = "offline_cuts";
    let dir = root.join("projects").join(slug);
    let cfg: ScriptCompileConfig = serde_json::from_value(
        read_json_opt(&root.join("fixture.json")).unwrap()["config"].clone(),
    )
    .unwrap();
    let kind = read_json_opt(&root.join("fixture.json")).unwrap()["expect"]
        .as_str()
        .unwrap()
        .to_owned();
    let outcome = compile_full_drama_pack(None, &root, slug, Some(cfg.clone())).await;
    if kind == "complete" {
        if let Err(e) = outcome {
            panic!("{}", e.message)
        }
        assert_eq!(pending_list(&root, &dir), json!([]));
        return;
    }
    let err = outcome.err().expect("缺失导演应中止");
    println!("{}", err.message);
    let items = pending_list(&root, &dir);
    let item = &items[0];
    assert_eq!(item["ep"], 1);
    let accept = kind == "offer";
    println!("preview {}", item["preview"]);
    assert_eq!(accept, !item["preview"].as_str().unwrap().is_empty());
    let token = item["token"].as_str().unwrap();
    let resume = || {
        Some(Resume {
            token: token.to_owned(),
            accept,
            low: !accept && item["low"] == true,
        })
    };
    let mut stale = cfg.clone();
    stale.target_episode_sec += 1;
    let e = recompile_with(None, &root, slug, 1, Some(stale), resume())
        .await
        .err()
        .unwrap();
    assert!(e.message.contains("未调用模型"), "{}", e.message);
    let result = recompile_with(None, &root, slug, 1, Some(cfg), resume()).await;
    if kind == "resume_ok" {
        if let Err(e) = result {
            panic!("{}", e.message);
        }
        assert_eq!(pending_list(&root, &dir), json!([]));
        assert!(!dir.join("drama/ep001_director_pending.json").exists());
        return;
    }
    let e = result.err().unwrap();
    println!(
        "续跑至假服务停止 {}",
        e.message.chars().take(120).collect::<String>()
    );
    assert!(!e.message.contains("未调用模型"));
    assert!(!dir.join("drama/drama_pack.json").exists());
}

#[test]
fn launch_duration_roundtrip_and_explicit_auto_override() {
    use crate::novel::presets::{import_text, CreationProfile};
    let ws = tempfile::tempdir().unwrap();
    let profile: CreationProfile = serde_json::from_value(json!({
        "episodeLength":{"mode":"exact","seconds":103}
    })).unwrap();
    let source = "剥下标签，展示下层图案。";
    import_text(ws.path(), "demo", "标签", source, profile, true).unwrap();
    let dir = ws.path().join("projects/demo");
    let profile = load_creation_profile(&dir, &Value::Null);
    let cfg = ScriptCompileConfig::resolve(None, &dir, &profile);
    assert!(cfg.duration_exact);
    assert_eq!(cfg.target_episode_sec, 103);
    let path = dir.join("drama/drama_pack.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    atomic_write_json(&path, &json!({"compile_config":{
        "targetEpisodeSec":117, "durationCeiling":true, "forceFullRecompile":true
    }})).unwrap();
    let saved = ScriptCompileConfig::resolve(None, &dir, &profile);
    assert!(saved.duration_ceiling && !saved.duration_exact && !saved.force_full_recompile);
    assert_eq!(saved.target_episode_sec, 117);
    let manual = ScriptCompileConfig::resolve(Some(Default::default()), &dir, &profile);
    assert_eq!(manual.target_episode_sec, 0);
    assert_eq!(std::fs::read_to_string(dir.join("chapters/ch_001.md")).unwrap().trim(), source);
}
