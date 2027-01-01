//! 只对分镜、归档及虚拟预算做验证。不创建图像、音频或视频。
use super::*;
use crate::drama::short_film::{
    prod_store_board::{save_film_storyboard, SaveFilmStoryboardInput},
    FilmShotReferenceIntent,
};

fn intent(spec: Value) -> Option<FilmShotReferenceIntent> {
    Some(serde_json::from_value(spec).unwrap())
}

pub(super) fn with_core(
    shots: Vec<FilmStoryboardShot>,
    core: Value,
) -> (tempfile::TempDir, FilmDeliveryInput) {
    let (ws, mut input) = setup(sample_shots());
    let saved = save_film_storyboard(
        ws.path(),
        SaveFilmStoryboardInput {
            slug: "film".into(),
            title: "试片".into(),
            director_plan: "".into(),
            shots,
            core_assets: Some(serde_json::from_value(core).unwrap()),
            guard: ProductionRevisionGuard {
                expected_rev: 1,
                expected_content_sha256: input.storyboard_sha.unwrap(),
            },
            note: None,
        },
    )
    .unwrap()
    .active_storyboard
    .unwrap();
    input.storyboard_rev = Some(saved.storyboard_rev);
    input.storyboard_sha = Some(saved.content_sha256);
    (ws, input)
}

#[test]
fn archive_never_reintroduces_names_from_sound_dressing_or_dialogue() {
    let mut s = sample_shots();
    s.truncate(1);
    s[0].dialogue[0].delivery = Some("phone_or_speaker".into());
    s[0].reference_intent = intent(json!({"visualRefs":[{"assetKey":"key","required":false}],
        "voiceOnlySpeakers":["老周"],"setDressing":["绒布","门铃"]}));
    let (ws, i) = with_core(
        s,
        json!([
            {"assetKey":"key","name":"怀表","kind":"prop","importance":"single_shot_key","visualSummary":"边缘刻有日期","bundledDetails":["表链"]},
            {"assetKey":"bell","name":"门铃","kind":"prop"},
            {"assetKey":"cloth","name":"绒布","kind":"prop"},
            {"assetKey":"glasses","name":"老花镜","kind":"prop"}
        ]),
    );
    let m = prepare(ws.path(), &i).unwrap();
    assert!(m.styled["character_sheets"].as_array().unwrap().is_empty());
    assert!(m.styled.to_string().contains("表链"));
    let r = publish(ws.path(), &i, m).unwrap();
    assert_eq!(r.references[0].images, ["怀表"]);
    assert!(r.references[0].audio.is_empty());
    let files = unpack(&r.path);
    let canvases = files["canvases.json"].as_array().unwrap();
    let node = canvases
        .iter()
        .flat_map(|c| c["nodes"].as_array().unwrap())
        .find(|n| n["type"] == "ai-video")
        .unwrap();
    let p = node["data"]["prompt"].as_str().unwrap();
    assert_eq!(p.matches("@drama{").count(), 1);
    for word in ["老花镜", "绒布", "门铃", "慢两分钟，正好。", "钟表滴答声"] {
        assert!(p.contains(word));
    }
}

#[test]
fn state_switch_separates_adjacent_shots_without_mutating_revisions() {
    let mut s = sample_shots();
    for (shot, state) in s.iter_mut().zip(["old", "new"]) {
        shot.reference_intent = intent(json!({"visualRefs":[{"assetKey":state,"required":true}]}));
    }
    let (ws, i) = with_core(
        s,
        json!([
            {"assetKey":"old","name":"怀表","kind":"prop","stateLabel":"破损"},
            {"assetKey":"new","name":"怀表","kind":"prop","stateLabel":"修复"}
        ]),
    );
    let first = prepare(ws.path(), &i).unwrap();
    let second = prepare(ws.path(), &i).unwrap();
    assert_eq!(
        first.pack["episodes"][0]["video_15s_blocks"],
        second.pack["episodes"][0]["video_15s_blocks"]
    );
    let r = publish(ws.path(), &i, first).unwrap();
    assert_eq!(r.references.len(), 2);
    assert_eq!(r.references[0].images, ["怀表·破损"]);
    assert_eq!(r.references[1].images, ["怀表·修复"]);
    assert_eq!(r.target_sec, 11.);
}

#[test]
fn explicit_assets_and_no_visual_intent_override_legacy_inference() {
    let mut s = sample_shots();
    for shot in &mut s {
        shot.reference_intent = intent(json!({"noVisualRefsNeeded":true}));
    }
    let (ws, i) = setup(s.clone());
    assert_eq!(
        prepare(ws.path(), &i).unwrap().pack["episodes"][0]["video_15s_blocks"][0]["referenced_assets"],
        json!([])
    );
    s[0].asset_refs = vec!["怀表".into()];
    let (ws, i) = setup(s.clone());
    let r = publish(ws.path(), &i, prepare(ws.path(), &i).unwrap()).unwrap();
    assert_eq!(r.references[0].images, ["怀表"]);
    s[0].asset_refs = vec!["char-001__outfit-44".into()];
    let (ws, i) = setup(s);
    assert!(prepare(ws.path(), &i)
        .err()
        .unwrap()
        .message
        .contains("outfit-44"));
}

#[test]
fn split_at_director_cut_before_dropping_required_images_and_fail_impossible_single() {
    let mut shots = sample_shots();
    for (n, s) in shots.iter_mut().enumerate() {
        s.props = (0..6).map(|j| format!("物件{n}-{j}")).collect();
        s.asset_refs = s.props.clone();
        s.reference_intent = intent(json!({"noVisualRefsNeeded":true}));
    }
    let (ws, mut i) = setup(shots.clone());
    let r = publish(ws.path(), &i, prepare(ws.path(), &i).unwrap()).unwrap();
    assert_eq!(r.tasks, 2);
    assert!(r.references.iter().all(|x| x.images.len() == 6));
    i.dialect = "happywan".into();
    assert_eq!(
        publish(ws.path(), &i, prepare(ws.path(), &i).unwrap())
            .unwrap()
            .tasks,
        1
    );
    shots[0].props = (1..=10).map(|j| format!("关键物{j}")).collect();
    shots[0].asset_refs = shots[0].props.clone();
    let (ws, i) = setup(shots);
    let err = prepare(ws.path(), &i).err().unwrap();
    assert!(
        err.message.contains("第 1 镜") && err.message.contains("10/9") && err.message.contains("关键物10")
    );
}

#[test]
fn unavailable_voice_is_never_a_dangling_tag() {
    let (ws, i) = setup(sample_shots());
    let drama = ws.path().join("projects/film/drama");
    fs::create_dir_all(&drama).unwrap();
    fs::write(drama.join("voice_casting.json"),json!({"characters":[
        {"character_id":"char-007","name":"老周","local_reference_audio":{"rel_path":"drama/voices/missing.wav"}}
    ]}).to_string()).unwrap();
    let m = prepare(ws.path(), &i).unwrap();
    assert!(!m.pack["episodes"][0]["video_15s_blocks"]
        .to_string()
        .contains("#voice/"));
    assert!(m
        .warnings
        .iter()
        .any(|w| w.contains("老周") && w.contains("无可用参考音")));
    publish(ws.path(), &i, m).unwrap();
}

/// 显式提供已有本地素材，不访问服务，不写源文件，不要求仓库附带任何声画样本。
#[test]
#[ignore = "需要用环境变量提供已有的短音色、长音色和 jpg 参考图"]
fn replay_bound_local_refs() {
    let mut s = sample_shots();
    let mut other = s[0].dialogue[0].clone();
    other.speaker = "师傅".into();
    other.line = "先放下。".into();
    s[1].dialogue = vec![other];
    let (ws, i) = setup(s);
    let dir = ws.path().join("projects/film/drama");
    for sub in ["voices", "reference_images"] {
        fs::create_dir_all(dir.join(sub)).unwrap();
    }
    let voice = dir.join("voices/char-001_breeze_ref.wav");
    let existing = |name: &str| std::env::var_os(name).unwrap();
    fs::copy(existing("NW_FILM_SHORT_VOICE"), &voice).unwrap();
    fs::copy(
        existing("NW_FILM_REF_JPG"),
        dir.join("reference_images/char-001.jpg"),
    )
    .unwrap();
    fs::write(
        dir.join("styled_assets.json"),
        json!({"character_sheets":[{"asset_id":"char-001","name":"老周","aliases":["师傅"]}]}).to_string(),
    )
    .unwrap();
    fs::write(
        dir.join("voice_casting.json"),
        json!({"characters":[{"character_id":"char-001","name":"老周"}]}).to_string(),
    )
    .unwrap();
    let material = prepare(ws.path(), &i).unwrap();
    let r = publish(ws.path(), &i, material).unwrap();
    assert_eq!(r.tasks, 1);
    let segment = &r.references[0];
    assert!(segment.images.iter().any(|n| n == "老周"));
    assert!(!segment.pending_images.iter().any(|n| n == "老周"));
    assert_eq!(segment.audio, ["老周"]);
    assert!(segment.audio_ms > 0);
    assert!(unpack(&r.path)["canvases.json"]
        .to_string()
        .contains("#voice/clip-char-001-ref:老周"));
    eprintln!("REPLAY real image=1 timbre=1 duration_ms={}", segment.audio_ms);
    fs::copy(existing("NW_FILM_LONG_VOICE"), &voice).unwrap();
    let msg = prepare(ws.path(), &i).err().unwrap().message;
    assert!(msg.contains("15000ms") && msg.contains("S01"), "{msg}");
}

#[test]
fn shared_key_respects_card_order_independent_identity_in_archive() {
    let mut shots = sample_shots();
    shots[0].reference_intent = intent(json!({"visualRefs":[
        {"assetKey":" badge ", "stateLabel":" 未启用 ","required":true}
    ]}));
    shots[1].reference_intent = intent(json!({"visualRefs":[
        {"assetKey":"徽章","stateLabel":"已启用","required":true}
    ]}));
    let mut core = json!([
        {"assetKey":"badge","name":"徽章","kind":"prop","stateLabel":" 已启用"},
        {"assetKey":"room","name":"前厅","kind":"location"},
        {"assetKey":"badge ","name":"徽章","kind":"prop","stateLabel":"未启用"}
    ]);
    for _ in 0..2 {
        let (ws, i) = with_core(shots.clone(), core.clone());
        let preview = preflight(ws.path(), &i).unwrap();
        let m = prepare(ws.path(), &i).unwrap();
        let r = publish(ws.path(), &i, m).unwrap();
        assert_eq!(json!(preview.references), json!(r.references));
        assert_eq!(r.references.len(), 2);
        let files = unpack(&r.path);
        let clips: Vec<_> = files["canvases.json"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| c["nodes"].as_array().unwrap())
            .filter(|n| n["type"] == "ai-video")
            .collect();
        assert_eq!(clips.len(), 2);
        for (index, label) in ["徽章·未启用", "徽章·已启用"].iter().enumerate() {
            assert_eq!(r.references[index].images, [*label]);
            let prompt = clips[index]["data"]["prompt"].as_str().unwrap();
            assert_eq!(prompt.matches("@drama{").count(), 1);
            assert!(prompt.contains(&format!(":{label}}}")));
        }
        core.as_array_mut().unwrap().reverse();
    }
}

#[test]
fn shared_key_never_silently_selects_a_card_or_collapses_aliases() {
    let cards = json!([
        {"assetKey":"k","name":"门","kind":"prop","stateLabel":"开"},
        {"assetKey":"k","name":"门","kind":"prop","stateLabel":"闭"}
    ]);
    for state in [Value::Null, json!("半开"), json!("开")] {
        let mut s = sample_shots();
        s[0].reference_intent = intent(json!({"visualRefs":[{"assetKey":"k","stateLabel":state}]}));
        let (ws, i) = with_core(s, cards.clone());
        if state == "开" {
            let dir = ws.path().join("projects/film/drama");
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("styled_assets.json"),
                json!({"prop_sheets":[
                    {"asset_id":"prop-001","name":"旧门","aliases":["门·开","门·闭"]}
                ]})
                .to_string(),
            )
            .unwrap();
        }
        let msg = preflight(ws.path(), &i).err().unwrap().message;
        assert_eq!(msg, prepare(ws.path(), &i).err().unwrap().message);
        if state == "开" {
            assert!(msg.contains("同一张素材卡"), "{msg}");
        } else {
            assert!(
                msg.contains("开") && msg.contains("闭") && msg.contains("k"),
                "{msg}"
            );
        }
    }
    let mut s = sample_shots();
    s[0].asset_refs = vec![" k ".into()];
    let (ws, i) = with_core(s, cards.clone());
    assert!(preflight(ws.path(), &i)
        .err()
        .unwrap()
        .message
        .contains("assetRefs"));
    let mut invalid = cards;
    invalid[1]["name"] = json!("窗");
    let (ws, i) = with_core(sample_shots(), invalid);
    assert!(preflight(ws.path(), &i).err().unwrap().message.contains("重复"));
}
