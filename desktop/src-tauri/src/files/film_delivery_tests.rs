//! 离线交付回归。复用短片剧本、分镜版本夹具，直接读取导出的成品。
use super::*;
use crate::drama::short_film::{
    prod_store_write::{import_film_script, save_film_script, ImportFilmScriptInput, SaveFilmScriptInput},
    tests::init_basic,
    tests_p0_production::{sample_shots, seed_storyboard_rev1},
    FilmStoryboardShot, ProductionRevisionGuard,
};
use std::{fs::File, io::Read};

const SCRIPT: &str = "  修表铺 · 夜\n老周：慢两分钟，正好。\n";
fn setup(shots: Vec<FilmStoryboardShot>) -> (tempfile::TempDir, FilmDeliveryInput) {
    let ws = tempfile::tempdir().unwrap();
    let root = ws.path();
    fs::create_dir_all(root.join("projects")).unwrap();
    let slug = "film";
    let commission = init_basic(root, slug, None).latest_commission.unwrap();
    let sc = import_film_script(
        root,
        ImportFilmScriptInput {
            slug: slug.into(),
            title: "慢两分钟".into(),
            script_text: SCRIPT.into(),
            note: None,
            expected_active_script_rev: None,
            expected_commission_rev: Some(commission.revision),
        },
    )
    .unwrap()
    .active_script
    .unwrap();
    let b = seed_storyboard_rev1(&root.join("projects/film"), &commission, &sc, shots);
    (
        ws,
        FilmDeliveryInput {
            slug: slug.into(),
            commission_rev: commission.revision,
            script_rev: sc.script_rev,
            script_sha: sc.content_sha256,
            storyboard_rev: Some(1),
            storyboard_sha: Some(b.content_sha256),
            format: "canvas".into(),
            aspect: "9:16".into(),
            dialect: "minimax_h3".into(),
            assets: true,
            voices: true,
            music: true,
            adapt: false,
            options: FilmOptions::default(),
        },
    )
}

fn unpack(path: &Path) -> std::collections::HashMap<String, Value> {
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(File::open(path).unwrap()));
    let mut files = std::collections::HashMap::new();
    for e in tar.entries().unwrap() {
        let mut e = e.unwrap();
        let key = e.path().unwrap().to_string_lossy().into_owned();
        if key.ends_with(".json") {
            let mut bytes = Vec::new();
            e.read_to_end(&mut bytes).unwrap();
            files.insert(key, serde_json::from_slice(&bytes).unwrap());
        }
    }
    files
}

#[test]
fn delivery_script_and_actual_v4_archive_with_no_chapters() {
    let (ws, mut i) = setup(sample_shots());
    let root = ws.path();
    let dir = root.join("projects/film");
    for dialect in ALL_VIDEO_DIALECTS {
        i.dialect = (*dialect).into();
        let m = prepare(root, &i).unwrap();
        let r = publish(root, &i, m).unwrap();
        assert_eq!(r.target_sec, 11.);
        assert!(r.requested_sec >= 11);
        assert_eq!(fs::read_to_string(r.output_dir.join("剧本.txt")).unwrap(), SCRIPT);
        assert!(r.output_dir.join("短片素材.aicassets").is_file());
        let data = unpack(&r.path);
        assert_eq!(data["manifest.json"]["formatVersion"], 4);
        let canvases = data["canvases.json"].to_string();
        for token in [
            "ai-video",
            "ai-shotlist",
            "慢两分钟，正好。",
            "老周摘下老花镜",
            "表针停在",
            "@drama{char-film-",
        ] {
            assert!(canvases.contains(token), "missing {token} in {dialect}");
        }
    }
    assert!(!dir.join("chapters/ch_001.md").exists());
    assert!(!dir.join("drama/drama_pack.json").exists());
    assert!(!dir.join("state/short_film/approval_current.json").exists());
}

#[test]
fn delivery_standard_keeps_fractional_time_and_catches_lost_dialogue() {
    let mut shots = sample_shots();
    shots.truncate(1);
    shots[0].end_sec = 1.625;
    shots[0].duration_sec = 1.625;
    let (ws, mut i) = setup(shots);
    i.format = "standard".into();
    i.assets = false;
    i.voices = false;
    i.music = false;
    let m = prepare(ws.path(), &i).unwrap();
    let mut damaged = m.pack.clone();
    let prompt = &mut damaged["episodes"][0]["video_15s_blocks"][0]["prompt"];
    *prompt = json!(prompt.as_str().unwrap().replace("慢两分钟，正好。", ""));
    let check = crate::files::film_projection::check_adaptation;
    check(&m.pack, &m.pack, &i.dialect).unwrap();
    assert!(check(&m.pack, &damaged, &i.dialect).is_err());
    let r = publish(ws.path(), &i, m).unwrap();
    assert_eq!(r.target_sec, 1.625);
    assert_eq!(r.requested_sec, 4);
    assert!(!r.path.join("短片素材.aicassets").exists());
    let pack = fs::read_to_string(r.path.join("02_分集音画同步剧本与分镜/分镜与剧本总包.json")).unwrap();
    assert!(pack.contains("1.625") && pack.contains("1625"));
}

#[test]
fn delivery_invalidates_queued_publish_but_allows_new_script_alone() {
    let (ws, mut i) = setup(sample_shots());
    let root = ws.path();
    let m = prepare(root, &i).unwrap();
    let sc = save_film_script(
        root,
        SaveFilmScriptInput {
            slug: i.slug.clone(),
            title: "慢两分钟".into(),
            script_text: "  新版剧本\n".into(),
            note: None,
            guard: ProductionRevisionGuard {
                expected_rev: i.script_rev,
                expected_content_sha256: i.script_sha.clone(),
            },
        },
    )
    .unwrap()
    .active_script
    .unwrap();
    assert!(publish(root, &i, m).is_err());
    assert_eq!(
        fs::read_dir(root.join("projects/film/exports/short_film"))
            .unwrap()
            .count(),
        0
    );
    i.script_rev = sc.script_rev;
    i.script_sha = sc.content_sha256;
    assert!(prepare(root, &i).is_err());
    i.format = "script".into();
    let r = publish(root, &i, prepare(root, &i).unwrap()).unwrap();
    assert_eq!(fs::read_to_string(&r.path).unwrap(), "  新版剧本\n");
}

#[test]
fn delivery_rejects_gap_and_mismatched_version() {
    let mut shots = sample_shots();
    shots[1].start_sec += 0.001;
    let (ws, i) = setup(shots);
    assert!(prepare(ws.path(), &i).is_err());
    let (ws, mut i) = setup(sample_shots());
    i.storyboard_sha = Some("bad".into());
    assert!(prepare(ws.path(), &i).is_err());
}

#[cfg(unix)]
#[test]
fn delivery_rejects_export_folder_link() {
    let (ws, i) = setup(sample_shots());
    let other = tempfile::tempdir().unwrap();
    let folder = ws.path().join("projects/film/exports/short_film");
    fs::create_dir_all(folder.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(other.path(), folder).unwrap();
    assert!(publish(ws.path(), &i, prepare(ws.path(), &i).unwrap()).is_err());
    assert_eq!(fs::read_dir(other.path()).unwrap().count(), 0);
}

/// 可选离线回放。输入为脱离项目的分镜快照，不读取真实配置或原项目，不调用编译模型。
#[test]
#[ignore = "需要 NW_FILM_FIXTURES 指向外部分镜 JSON 目录"]
fn replay_local_film_boards() {
    let inputs = PathBuf::from(std::env::var_os("NW_FILM_FIXTURES").unwrap());
    let mut count = 0;
    for entry in fs::read_dir(inputs).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let doc: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let shots: Vec<FilmStoryboardShot> = serde_json::from_value(doc["shots"].clone()).unwrap();
        let (ws, mut i) = if doc["coreAssets"].is_array() {
            references::with_core(shots.clone(), doc["coreAssets"].clone())
        } else {
            setup(shots.clone())
        };
        i.voices = false;
        i.music = false;
        if !doc["styled"].is_null() {
            let folder = ws.path().join("projects/film/drama");
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("styled_assets.json"), doc["styled"].to_string()).unwrap();
        }
        for dialect in ALL_VIDEO_DIALECTS {
            i.dialect = (*dialect).into();
            let m = prepare(ws.path(), &i).unwrap_or_else(|e| panic!("{path:?} {e:?}"));
            let blocks = m.pack["episodes"][0]["video_15s_blocks"].as_array().unwrap();
            let mut seen = 0;
            for b in blocks {
                for c in b["camera_shots"].as_array().unwrap() {
                    let s = &shots[seen];
                    assert_eq!(c["frame"], s.visual_action);
                    assert_eq!(c["id"], s.shot_id);
                    assert_eq!(c["sound"], s.ambient_sfx);
                    for reference in &s.asset_refs {
                        if reference.starts_with("@drama{") {
                            assert!(b["prompt"].as_str().unwrap().contains(reference));
                        }
                    }
                    seen += 1;
                }
            }
            assert_eq!(seen, shots.len());
            let r = publish(ws.path(), &i, m).unwrap();
            assert_eq!(r.target_sec, shots.last().unwrap().end_sec);
            let archive = unpack(&r.path);
            assert_eq!(archive["manifest.json"]["formatVersion"], 4);
            let counts: Vec<_> = r.references.iter().map(|t| t.images.len()).collect();
            eprintln!(
                "REPLAY {:?} {dialect} shots={seen} seconds={} requested={} images={counts:?}",
                path.file_stem().unwrap(),
                r.target_sec,
                r.requested_sec
            );
            count += 1;
        }
    }
    assert!(count > 0);
}

#[path = "film_reference_tests.rs"]
mod references;

#[path = "film_preflight_tests.rs"]
mod preflight_cases;

#[path = "film_edit_tests.rs"]
mod edit;
