//! 仅用临时短稿与目录内素材标记验证声音计划、过期、批准和去重边界。
use super::*;
use crate::audiobook::sfx_matcher::SfxEntry;
fn make() -> (tempfile::TempDir, std::path::PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().canonicalize().unwrap().join("projects/try");
    fs::create_dir_all(dir.join("chapters")).unwrap();
    fs::create_dir_all(dir.join("drama")).unwrap();
    fs::write(dir.join("chapters/ch_001.md"), "# 纸页\n他翻书。沙。沙。").unwrap();
    atomic_write_json(&dir.join("project.json"),&json!({"project_mode":"ip_story","creation_profile":{"episodeLength":{"mode":"ceiling","seconds":20}}})).unwrap();
    atomic_write_json(
        &dir.join("story_bible.json"),
        &json!({"project_mode":"ip_story","creative_intent":"无对白，保留环境声"}),
    )
    .unwrap();
    (temp, dir)
}
fn input() -> Value {
    json!({"seconds":19,"idea":"音乐提前退开","music":{"title":"原创","start_sec":1,"end_sec":18,"prompt":"Original instrumental","quiet":[[3,5]]},
        "effects":[{"name":"书","anchor":"他翻书","at_sec":2},{"name":"书","anchor":"他翻书","at_sec":3},{"name":"书","anchor":"沙","at_sec":3},{"name":"书","anchor":"折纸","at_sec":3},{"name":"不存在","anchor":"他翻书","at_sec":2}]})
}
fn entry() -> SfxEntry {
    SfxEntry {
        name: "书".into(),
        rel: "paper.wav".into(),
        path: "paper.wav".into(),
        kind: "oneshot".into(),
        triggers: vec![],
    }
}
#[test]
fn names_and_evidence_are_unique_and_explicit_negative_beats_suggestions() {
    let (_tmp, d) = make();
    let mut s = source(&d).unwrap();
    let mut draft = input();
    assert!(design::check(&mut draft).is_ok());
    let out = design::assemble(&s, &draft, &[entry()]).unwrap();
    assert_eq!(out["effects"].as_array().unwrap().len(), 1);
    assert_eq!(out["missing"].as_array().unwrap().len(), 2);
    draft["missing"] = json!(["自行车铃", " 自行车铃 ", " "]);
    assert_eq!(
        design::assemble(&s, &draft, &[entry()]).unwrap()["missing"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert_eq!(
        design::assemble(&s, &draft, &[entry(), entry()]).unwrap()["effects"],
        json!([])
    );
    assert!(no_effects(
        &json!({"creative_intent":"声音要求：无对白、无音效"})
    ));
    assert!(!no_effects(
        &json!({"creative_intent":"无对白，保留自然声"})
    ));
    s.no_fx = true;
    s.no_music = true;
    let silent = design::assemble(&s, &draft, &[entry()]).unwrap();
    assert_eq!(silent["music"], Value::Null);
    assert_eq!(silent["effects"], json!([]));
    draft["seconds"] = json!(21);
    assert!(design::assemble(&s, &draft, &[]).is_err());
    draft["music"]["quiet"] = json!([[4, 27]]);
    assert!(design::check(&mut draft).is_err());
}
#[test]
fn preserve_old_work_recheck_source_before_save_and_invalidate_after_edit() {
    let (_tmp, dir) = make();
    let before = json!({"selected_direction_id":"B","directions":[{"direction_id":"A"},{"direction_id":"B","pure_instrumental_beds":[{"title":"旧作"}],"character_vocal_songs":[{"title":"歌词"}]}]});
    let s = source(&dir).unwrap();
    let plan = design::assemble(&s, &input(), &[]).unwrap();
    atomic_write_json(&dir.join(FILE), &before).unwrap();
    assert!(commit(&dir, None, &s, plan.clone()).is_err());
    assert_eq!(load_pack(&dir).unwrap(), Some(before.clone()));
    commit(&dir, Some(before.clone()), &s, plan.clone()).unwrap();
    let latest = load_pack(&dir).unwrap().unwrap();
    assert_eq!(
        latest["directions"][1]["pure_instrumental_beds"][0]["title"],
        "旧作"
    );
    assert_eq!(
        latest["directions"][1]["character_vocal_songs"],
        before["directions"][1]["character_vocal_songs"]
    );
    assert!(current(&dir, &latest["story_score"]));
    fs::write(dir.join("chapters/ch_001.md"), "新版").unwrap();
    assert!(!current(&dir, &latest["story_score"]));
    assert!(commit(&dir, Some(latest), &s, plan).is_err());
    atomic_write_json(
        &dir.join("project.json"),
        &json!({"project_mode":"serial_novel"}),
    )
    .unwrap();
    atomic_write_json(
        &dir.join("story_bible.json"),
        &json!({"project_mode":"serial_novel"}),
    )
    .unwrap();
    assert!(source(&dir).is_err());
}
#[test]
fn no_wrong_source_or_broken_music_pack_fallback() {
    let (_tmp, dir) = make();
    fs::write(dir.join(FILE), "[").unwrap();
    assert!(load_pack(&dir).is_err());
    fs::write(dir.join("chapters/ch_002.md"), "下一章").unwrap();
    assert!(source(&dir).is_err());
}

#[test]
fn local_name_is_not_permission_to_invent_a_sound() {
    let mut s = entry();
    s.name = "撕纸撕胶带".into();
    s.triggers = vec!["撕纸".into(), "撕开".into()];
    assert!(!evidenced(&s, "把宣纸对折，装进口袋。"));
    assert!(evidenced(&s, "那张信纸被他撕成了四块。"));
    assert!(!evidenced(&s, "撕开信封，却听不见一点声音"));
    s.name = "衣服摩擦".into();
    s.triggers = vec!["衣袖".into()];
    assert!(!evidenced(&s, "他从抽屉里拿出了钥匙。"));
    assert!(evidenced(&s, "衣角轻轻蹭过扶手。"));
    s.name = "wind chime".into();
    s.triggers = vec!["chimes".into()];
    assert!(evidenced(&s, "The porch chimes ring once."));
}

#[test]
fn handoff_keeps_manual_tracks_only_current_score_and_unmodified_disk() {
    let (_tmp, d) = make();
    let mut old = json!({"selected_direction_id":"A","directions":[{"direction_id":"A",
        "pure_instrumental_beds":[{"track_id":"custom","title":"用户音乐"}]}]});
    atomic_write_json(&d.join(FILE), &old).unwrap();
    assert_eq!(for_use(&d).as_ref(), Some(&old));
    let src = source(&d).unwrap();
    let mk = || design::assemble(&src, &input(), &[entry()]).unwrap();
    old = design::attach(Some(old), mk()).unwrap();
    let first = old["story_score"]["music"]["track_id"]
        .as_str()
        .unwrap()
        .to_string();
    let latest = design::attach(Some(old), mk()).unwrap();
    atomic_write_json(&d.join(FILE), &latest).unwrap();
    let second = latest["story_score"]["music"]["track_id"].as_str().unwrap();
    let doc = for_use(&d).unwrap();
    let beds = |v: &Value| {
        v["directions"][0]["pure_instrumental_beds"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(beds(&doc), 2);
    assert!(audio_filter(&d)(second));
    assert!(!audio_filter(&d)(&first));
    assert!(brief(Some(&doc)).contains("音乐留白"));
    assert!(brief(Some(&doc)).contains("他翻书"));
    fs::write(d.join("chapters/ch_001.md"), "重写稿").unwrap();
    let doc = for_use(&d).unwrap();
    assert_eq!(beds(&doc), 1);
    assert!(audio_filter(&d)("custom"));
    assert!(!audio_filter(&d)(second));
    assert!(doc.get("story_score").is_none());
    assert!(!brief(Some(&doc)).contains("他翻书"));
    assert_eq!(load_pack(&d).unwrap().unwrap(), latest);
}

#[test]
fn large_foley_library_prioritizes_the_manuscript_without_sharing_paths() {
    let root = tempfile::TempDir::new().unwrap();
    let mut all: Vec<_> = (0..200)
        .map(|n| SfxEntry {
            name: format!("effect {n}"),
            ..entry()
        })
        .collect();
    all.last_mut().unwrap().triggers = vec!["ring".into()];
    all.push(entry());
    all.push(entry());
    let doc = library::catalog(root.path(), &all, "A bell will RING");
    let rows = doc.as_array().unwrap();
    assert_eq!(rows.len(), 180);
    assert_eq!(rows[0][0], "effect 199");
    assert!(rows.iter().all(|row| row[0] != "书"));
    assert!(!doc.to_string().contains("paper.wav"));
}

#[test]
fn handoff_sends_action_anchors_even_when_the_score_is_silent() {
    let (_tmp, dir) = make();
    let src = source(&dir).unwrap();
    let mut sheet = input();
    sheet["music"] = Value::Null;
    let doc = design::attach(None, design::assemble(&src, &sheet, &[entry()]).unwrap()).unwrap();
    atomic_write_json(&dir.join(FILE), &doc).unwrap();
    let b = brief(for_use(&dir).as_ref());
    assert!(b.contains("他翻书") && b.contains("不加配乐"));
    assert!(!b.contains("预计入退"));
}

#[test]
fn garment_and_writing_need_an_action_and_matching_material() {
    let mut e = entry();
    e.name = "衣服摩擦".into();
    assert!(evidenced(&e, "将衬衫的下摆仔细掖好。"));
    assert!(!evidenced(&e, "外套搭在椅背上。"));
    assert!(!evidenced(&e, "把纸张塞进书里。"));
    e.name = "钢笔写字".into();
    assert!(evidenced(&e, "在卡片上签名。"));
    assert!(!evidenced(&e, "用平板电脑填写表格和地址。"));
    assert!(!evidenced(&e, "她盯着桌上的单据。"));
}

#[test]
fn optional_natural_tail_must_be_a_local_hit_and_reach_the_director() {
    let (_tmp, dir)=make();
    let src=source(&dir).unwrap();
    for (flag,kind,ok) in [(json!(true),"oneshot",true),(json!(true),"ambience",false),
        (json!("true"),"oneshot",false),(json!(null),"oneshot",false)] {
        let mut sheet=input();
        sheet["effects"][0]["carry_tail"]=flag;
        let mut sound=entry();
        sound.kind=kind.into();
        let score=design::assemble(&src,&sheet,&[sound]).unwrap();
        assert_eq!(score["effects"][0]["carry_tail"]==true,ok);
        let doc=design::attach(None,score).unwrap();
        assert_eq!(brief(Some(&doc)).contains("可留自然余响的动作"),ok);
    }
}
