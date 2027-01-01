//! 短片视觉交付离线单测 —— 验证风格继承与显式覆盖、身份资料保真、多态母图依赖连线及常规小说隔离。

use super::*;
use crate::files::archive_assets::build_whitelisted_assets_and_media;
use crate::files::archive_nodes::AiCanvasExportOptions;
use crate::files::archive_setup_canvas::build_full_asset_setup_canvas;
use crate::files::archive_v4::{build_v4_project_package, V4ExportContext};
use serde_json::json;

#[test]
fn style_priority_override_beats_inherited_and_commission() {
    let mut styled = json!({
        "visual_style_anchor": "国风工笔水墨",
        "character_sheets": [{"asset_id": "char-001", "name": "旧角色"}],
        "scene_sheets": [], "prop_sheets": []
    });
    apply(&mut styled, "黏土定格动画，温暖手工质感", "想拍一个赛博朋克短片");
    assert_eq!(styled["visual_style_anchor"], "黏土定格动画，温暖手工质感");
    assert_eq!(styled["visual_style_source"], "override");
    assert_eq!(styled["visual_style_locked"], true);
    let vs = project_visual_style(&styled).unwrap();
    assert_eq!(vs["prompt"], "黏土定格动画，温暖手工质感");
    assert_eq!(vs["locked"], true);
}

#[test]
fn style_inherits_real_project_anchor_without_overwriting() {
    let mut styled = json!({ "visual_style_anchor": "暖调水彩绘本风", "character_sheets": [], "scene_sheets": [], "prop_sheets": [] });
    apply(&mut styled, "", "想做一个 AI 动画短片");
    assert_eq!(styled["visual_style_anchor"], "暖调水彩绘本风");
    assert_eq!(styled["visual_style_source"], "inherited");
    assert_eq!(styled["visual_style_locked"], true);
}

#[test]
fn style_extracts_explicit_commission_cues_and_respects_negation() {
    assert_eq!(extract_commission_style("不要做成 3D 动画"), None);
    assert_eq!(extract_commission_style("不使用黏土动画，改用水彩"), Some("水彩画风格".into()));
    let mut tinman = json!({ "visual_style_anchor": NORMALIZER_DEFAULT_STYLE, "character_sheets": [], "scene_sheets": [], "prop_sheets": [] });
    apply(&mut tinman, "", "想做一个适合做成 AI 动画的短片，大概两分钟左右，带点童话气质又有点暖。");
    assert_eq!(tinman["visual_style_anchor"], "AI 动画，童话气质");
    assert_eq!(tinman["visual_style_source"], "commission");
    assert_eq!(tinman["visual_style_locked"], false);
    let vs = project_visual_style(&tinman).unwrap();
    assert_eq!(vs["locked"], false);
    assert_eq!(vs["prompt"], "AI 动画，童话气质");

    let mut negated = json!({ "visual_style_anchor": NORMALIZER_DEFAULT_STYLE, "character_sheets": [], "scene_sheets": [], "prop_sheets": [] });
    apply(&mut negated, "", "不要动漫，别做水彩，想看真人实拍的短片");
    assert_eq!(negated["visual_style_anchor"], "实拍写实质感");
    assert_eq!(negated["visual_style_source"], "commission");
}

#[test]
fn neutral_short_film_omits_visual_style_while_novel_keeps_legacy_default() {
    let mut neutral = json!({ "visual_style_anchor": NORMALIZER_DEFAULT_STYLE, "character_sheets": [], "scene_sheets": [], "prop_sheets": [] });
    apply(&mut neutral, "", "我们是一家便携泛光灯品牌，想拍一条两分半钟轻喜剧短片，不要露营风光大片。");
    assert_eq!(neutral["visual_style_anchor"], "");
    assert_eq!(neutral["visual_style_source"], "none");
    assert!(project_visual_style(&neutral).is_none());
    assert!(project_default_settings(&neutral, &AiCanvasExportOptions::default()).get("visualStyle").is_none());

    // 常规小说路径（未调用 film_visual::apply）保持 100% 旧行为
    let novel_styled = json!({ "visual_style_anchor": NORMALIZER_DEFAULT_STYLE });
    let novel_settings = project_default_settings(&novel_styled, &AiCanvasExportOptions::default());
    assert_eq!(novel_settings["visualStyle"]["prompt"], NORMALIZER_DEFAULT_STYLE);
    assert_eq!(novel_settings["visualStyle"]["locked"], true);
}

#[test]
fn short_film_assets_preserve_identity_fidelity_and_isolate_novel_defaults() {
    let tmp = tempfile::tempdir().unwrap();
    let mut short_styled = json!({
        "character_sheets": [
            { "asset_id": "char-film-001", "name": "小铁人·右踝有滑轮", "base_name": "小铁人", "appearance": "矮小的旧金属拼装身躯，胸前嵌半块褪色站牌", "primary_sheet_prompt": "小铁人·右踝有滑轮，矮小的旧金属拼装身躯。角色定妆。", "short_film_card": true },
            { "asset_id": "char-film-002", "name": "大姑", "base_name": "大姑", "role": "海产铺掌柜", "age_band": "中年", "gender": "女", "appearance": "五十六岁海边小镇中年女性，系碎花围裙", "short_film_card": true }
        ],
        "scene_sheets": [
            { "asset_id": "scene-film-001", "name": "老海产干货铺", "spatial_notes": "正午强光斜切进狭窄干货铺", "four_view_prompt": "老海产干货铺，正午强光斜切进狭窄干货铺。空场景四视图。", "short_film_card": true }
        ],
        "prop_sheets": [
            { "asset_id": "prop-film-001", "name": "老式卧式冰柜", "description": "用了近三十年的白漆卧式冰柜", "image_generation_prompt": "老式卧式冰柜，白漆外壳泛黄。道具设定图。", "short_film_card": true }
        ]
    });
    apply(&mut short_styled, "", "海边小镇家庭短片");

    let built = build_whitelisted_assets_and_media(tmp.path(), "测试短片", &short_styled, &json!({}), false).unwrap();
    let chars = built.drama_library["characters"].as_array().unwrap();
    // 小铁人未提供年龄/性别/常服/音色，绝不伪造青年、男、日常常服或招牌动作
    let tin = &chars[0];
    assert_eq!(tin["identity"], "小铁人");
    assert!(tin.get("ageBand").is_none());
    assert!(tin.get("gender").is_none());
    assert!(tin.get("wardrobeDefault").is_none());
    assert!(tin.get("personality").is_none());
    assert!(tin.get("voiceNotes").is_none());
    assert_eq!(tin["actions"].as_array().unwrap().len(), 0);
    assert!(!tin["summary"].as_str().unwrap().contains("核心角色"));

    // 大姑明确提供了角色/年龄段/性别，完整保留
    let aunt = &chars[1];
    assert_eq!(aunt["identity"], "海产铺掌柜");
    assert_eq!(aunt["ageBand"], "中年");
    assert_eq!(aunt["gender"], "女");

    // 场景不伪造“夜晚”或“电影级戏剧光影层次”；道具不伪造“标准手持尺寸”
    let scene = &built.drama_library["scenes"][0];
    assert!(scene.get("timeOfDay").is_none());
    assert!(scene.get("atmosphere").is_none());
    let prop = &built.drama_library["props"][0];
    assert!(!prop["summary"].as_str().unwrap().contains("标准手持尺寸"));

    // 常规小说路径保持旧兜底不变
    let novel_styled = json!({
        "character_sheets": [{"asset_id": "char-001", "name": "主角", "appearance": "黑发"}],
        "scene_sheets": [{"asset_id": "scene-001", "name": "大厅"}],
        "prop_sheets": [{"asset_id": "prop-001", "name": "玉佩"}]
    });
    let novel_built = build_whitelisted_assets_and_media(tmp.path(), "测试小说", &novel_styled, &json!({}), false).unwrap();
    assert_eq!(novel_built.drama_library["characters"][0]["ageBand"], "青年");
    assert_eq!(novel_built.drama_library["scenes"][0]["timeOfDay"], "夜晚");
    assert!(novel_built.drama_library["props"][0]["summary"].as_str().unwrap().contains("标准手持尺寸"));
}

#[test]
fn setup_canvas_wires_mother_state_edges_and_v4_package_keeps_drama_mentions() {
    let tmp = tempfile::tempdir().unwrap();
    let desc_clean = join_clean_desc("背书包的小学生。", &["旧书包".into()], "孩子");
    assert_eq!(desc_clean, "背书包的小学生，包含旧书包");
    assert!(!desc_clean.contains("。，"));

    let p_child = format_short_film_card_prompt(
        "character",
        "小铁人·右踝无滑轮",
        "仅右踝轮位空出，露出短金属支脚。",
        "角色定妆，统一造型。",
        Some(("char-film-a", "小铁人·右踝有滑轮")),
    );
    assert!(p_child.contains("@drama{char-film-a:小铁人·右踝有滑轮}"));
    assert!(!p_child.contains("。。"));

    let mut styled = json!({
        "character_sheets": [
            { "asset_id": "char-film-a", "name": "小铁人·右踝有滑轮", "base_name": "小铁人", "appearance": "旧金属拼装小人", "primary_sheet_prompt": "小铁人·右踝有滑轮，旧金属拼装小人。角色定妆。", "short_film_card": true },
            { "asset_id": "char-film-b", "name": "小铁人·右踝无滑轮", "base_name": "小铁人", "state_parent_asset_id": "char-film-a", "state_parent_name": "小铁人·右踝有滑轮", "appearance": "右踝轮位空出", "primary_sheet_prompt": p_child, "short_film_card": true }
        ],
        "scene_sheets": [], "prop_sheets": []
    });
    apply(&mut styled, "", "想做一个 AI 动画短片，带点童话气质");

    let built = build_whitelisted_assets_and_media(tmp.path(), "到站请叫我", &styled, &json!({}), false).unwrap();
    let (nodes, edges, summary) = build_full_asset_setup_canvas(&styled, &built.drama_library, &[]);
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0]["source"], "node-setup-char-001");
    assert_eq!(edges[0]["target"], "node-setup-char-002");
    assert_eq!(edges[0]["sourceHandle"], "right");
    assert_eq!(edges[0]["targetHandle"], "left");
    assert!(summary.contains("AI 动画，童话气质"));
    assert!(nodes.iter().any(|n| n["id"] == "node-setup-char-002"
        && n["data"]["prompt"].as_str().unwrap().contains("@drama{char-film-a:小铁人·右踝有滑轮}")));

    // 验证打入完整 v4 归档包后，Canvas[0] 连线、@drama 母图胶囊与非强制写实 visualStyle 均完整保留
    let opts = AiCanvasExportOptions { video_aspect_ratio: "16:9".into(), ..Default::default() };
    let pkg = build_v4_project_package(
        "p1_test", "到站请叫我", "剧本原文", &styled, &json!({"episodes": []}), None, &[], &[],
        &built, None, &opts, 1_700_000_000_000,
        &V4ExportContext { project_id: "series-1", lineage_id: "lin-1", content_time: 1_700_000_000_000, previous_exchange: None },
    ).unwrap();
    let project_json: Value = serde_json::from_slice(&pkg.json_entries.iter().find(|e| e.path == "project.json").unwrap().bytes).unwrap();
    assert_eq!(project_json["defaultSettings"]["visualStyle"]["prompt"], "AI 动画，童话气质");
    assert_eq!(project_json["defaultSettings"]["visualStyle"]["locked"], false);
    assert_eq!(project_json["defaultSettings"]["generation"]["videoAspectRatio"], "16:9");

    let canvases: Vec<Value> = serde_json::from_slice(&pkg.json_entries.iter().find(|e| e.path == "canvases.json").unwrap().bytes).unwrap();
    let setup_edges = canvases[0]["edges"].as_array().unwrap();
    assert_eq!(setup_edges.len(), 1);
    assert_eq!(setup_edges[0]["source"], "node-setup-char-001");
    assert_eq!(setup_edges[0]["target"], "node-setup-char-002");
    let child_prompt = canvases[0]["nodes"].as_array().unwrap().iter()
        .find(|n| n["id"] == "node-setup-char-002").unwrap()["data"]["prompt"].as_str().unwrap();
    assert!(child_prompt.contains("@drama{char-film-a:小铁人·右踝有滑轮}"));

    // 常规小说路径：即使节点含相同字段名，未启用 short_film_visual_mode 时不产生边
    let mut novel_styled = styled.clone();
    novel_styled.as_object_mut().unwrap().remove("short_film_visual_mode");
    let (_, novel_edges, _) = build_full_asset_setup_canvas(&novel_styled, &built.drama_library, &[]);
    assert!(novel_edges.is_empty());
}

#[test]
fn end_to_end_film_delivery_wires_multistate_edges_and_truthful_assets() {
    use crate::drama::short_film::{
        prod_store_board::{save_film_storyboard, SaveFilmStoryboardInput},
        prod_store_write::{import_film_script, ImportFilmScriptInput},
        tests::init_basic,
        tests_p0_production::{sample_shots, seed_storyboard_rev1},
        FilmShotReferenceIntent, ProductionRevisionGuard,
    };
    use crate::files::film_delivery::{prepare, publish, FilmDeliveryInput, FilmOptions};
    use std::{fs::File, io::Read};

    let ws = tempfile::tempdir().unwrap();
    let root = ws.path();
    std::fs::create_dir_all(root.join("projects")).unwrap();
    let commission = init_basic(root, "tinman", None).latest_commission.unwrap();
    let sc = import_film_script(
        root,
        ImportFilmScriptInput {
            slug: "tinman".into(),
            title: "到站请叫我".into(),
            script_text: "旧地铁隧道，小铁人拆下右脚踝滑轮装进黄巴士。\n".into(),
            note: None,
            expected_active_script_rev: None,
            expected_commission_rev: Some(commission.revision),
        },
    )
    .unwrap()
    .active_script
    .unwrap();
    let mut shots = sample_shots();
    shots[0].reference_intent = Some(serde_json::from_value::<FilmShotReferenceIntent>(json!({
        "visualRefs": [{"assetKey": "tin", "stateLabel": "有滑轮", "required": true}]
    })).unwrap());
    shots[1].reference_intent = Some(serde_json::from_value::<FilmShotReferenceIntent>(json!({
        "visualRefs": [{"assetKey": "tin", "stateLabel": "无滑轮", "required": true}]
    })).unwrap());
    let b0 = seed_storyboard_rev1(&root.join("projects/tinman"), &commission, &sc, shots.clone());
    let saved = save_film_storyboard(
        root,
        SaveFilmStoryboardInput {
            slug: "tinman".into(),
            title: "到站请叫我".into(),
            director_plan: "童话微缩动画质感".into(),
            shots,
            core_assets: Some(serde_json::from_value(json!([
                {"assetKey":"tin","name":"小铁人","kind":"character","stateLabel":"有滑轮","visualSummary":"旧金属拼装小人。","bundledDetails":["站牌胸片"]},
                {"assetKey":"tin","name":"小铁人","kind":"character","stateLabel":"无滑轮","visualSummary":"右踝轮位空出。","bundledDetails":["短金属支脚"]}
            ])).unwrap()),
            guard: ProductionRevisionGuard { expected_rev: 1, expected_content_sha256: b0.content_sha256 },
            note: None,
        },
    )
    .unwrap()
    .active_storyboard
    .unwrap();

    let mut input = FilmDeliveryInput {
        slug: "tinman".into(),
        commission_rev: commission.revision,
        script_rev: sc.script_rev,
        script_sha: sc.content_sha256,
        storyboard_rev: Some(saved.storyboard_rev),
        storyboard_sha: Some(saved.content_sha256),
        format: "canvas".into(),
        aspect: "16:9".into(),
        dialect: "minimax_h3".into(),
        assets: true,
        voices: false,
        music: false,
        adapt: false,
        options: FilmOptions { visual_style: "微缩定格动画，温暖童话光影".into(), ..Default::default() },
    };
    let r = publish(root, &input, prepare(root, &input).unwrap()).unwrap();
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(File::open(&r.path).unwrap()));
    let mut files = std::collections::HashMap::<String, Value>::new();
    for e in tar.entries().unwrap() {
        let mut e = e.unwrap();
        let k = e.path().unwrap().to_string_lossy().into_owned();
        if k.ends_with(".json") {
            let mut s = Vec::new();
            e.read_to_end(&mut s).unwrap();
            files.insert(k, serde_json::from_slice(&s).unwrap());
        }
    }
    assert_eq!(files["project.json"]["defaultSettings"]["visualStyle"]["prompt"], "微缩定格动画，温暖童话光影");
    assert_eq!(files["project.json"]["defaultSettings"]["visualStyle"]["locked"], true);
    let chars = files["contents.json"]["project"]["data"]["dramaAssets"]["characters"].as_array().unwrap();
    assert_eq!(chars.len(), 2);
    assert!(chars[0].get("ageBand").is_none() && chars[0].get("gender").is_none());
    let setup = &files["canvases.json"].as_array().unwrap()[0];
    let edges = setup["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0]["source"], "node-setup-char-001");
    assert_eq!(edges[0]["target"], "node-setup-char-002");
    let p2 = setup["nodes"].as_array().unwrap().iter().find(|n| n["id"] == "node-setup-char-002").unwrap()["data"]["prompt"].as_str().unwrap();
    assert!(p2.contains("@drama{char-film-") && !p2.contains("。，") && !p2.contains("。。"));
    // 无显式覆盖且委托未指定风格时，不强锁写实母风格
    input.options.visual_style = String::new();
    let m_neutral = prepare(root, &input).unwrap();
    let r_neutral = publish(root, &input, m_neutral).unwrap();
    let mut tar2 = tar::Archive::new(flate2::read::GzDecoder::new(File::open(&r_neutral.path).unwrap()));
    for e in tar2.entries().unwrap() {
        let mut e = e.unwrap();
        if e.path().unwrap().to_string_lossy() == "project.json" {
            let mut s = Vec::new();
            e.read_to_end(&mut s).unwrap();
            let pj: Value = serde_json::from_slice(&s).unwrap();
            assert!(pj["defaultSettings"].get("visualStyle").is_none());
        }
    }
}
