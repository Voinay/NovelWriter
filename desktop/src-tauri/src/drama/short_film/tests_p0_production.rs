//! P0 离线回归：短片制作主链路（导入剧本、手改与乐观锁、恢复版本、过期拦截与交付锁快照）。

use std::fs;

use crate::drama::campaign::locks::with_project_lock;
use crate::novel::storage::atomic_write_json;

use super::prod_delivery::{
    load_verified_delivery_snapshot, load_verified_delivery_snapshot_locked,
    FilmDeliveryVerifyInput,
};
use super::prod_lint::lint_storyboard;
use super::prod_store_board::{
    restore_film_production, save_film_storyboard, RestoreFilmProductionInput,
    SaveFilmStoryboardInput,
};
use super::prod_store_read::prod_root;
use super::prod_store_state::get_film_production_state;
use super::prod_store_write::{
    import_film_script, save_film_script, ImportFilmScriptInput, SaveFilmScriptInput,
};
use super::prod_types::{
    compute_asset_roster, compute_total_duration_sec, storyboard_content_sha256,
    FilmShotDialogueLine, FilmStoryboardShot, ProductionManifest, ProductionRevisionGuard,
    ProductionSourceAnchor, ShortFilmStoryboardRevision,
};
use super::store::{save_commission_revision, SaveShortFilmCommissionInput};
use super::tests::{clean_ws, init_basic, temp_ws};

pub(crate) fn sample_shots() -> Vec<FilmStoryboardShot> {
    vec![
        FilmStoryboardShot {
            shot_id: "S01".into(),
            shot_number: 1,
            scene_heading: "内景·修表铺·夜".into(),
            start_sec: 0.0,
            end_sec: 5.0,
            duration_sec: 5.0,
            shot_size: "近景".into(),
            camera_movement: "固定".into(),
            visual_action: "老周摘下老花镜，把怀表放到绒布上。".into(),
            dialogue: vec![FilmShotDialogueLine {
                speaker: "老周".into(),
                line: "慢两分钟，正好。".into(),
                vocal_note: Some("低沉、平稳".into()),
                delivery: Some("on_screen".into()),
            }],
            ambient_sfx: "钟表滴答声".into(),
            music_cue: "静默".into(),
            subtitle_text: String::new(),
            transition: "硬切".into(),
            characters: vec!["老周".into()],
            locations: vec!["修表铺".into()],
            props: vec!["怀表".into(), "老花镜".into()],
            asset_refs: vec![],
            reference_intent: None,
            director_note: Some("注意灯光打在表盘反光上".into()),
        },
        FilmStoryboardShot {
            shot_id: "S02".into(),
            shot_number: 2,
            scene_heading: "内景·修表铺·夜".into(),
            start_sec: 5.0,
            end_sec: 11.0,
            duration_sec: 6.0,
            shot_size: "特写".into(),
            camera_movement: "缓推".into(),
            visual_action: "表针停在十一点五十八分，门铃轻响。".into(),
            dialogue: vec![],
            ambient_sfx: "铜门铃轻响".into(),
            music_cue: "大提琴单音渐入".into(),
            subtitle_text: String::new(),
            transition: "淡出".into(),
            characters: vec!["老周".into()],
            locations: vec!["修表铺".into()],
            props: vec!["怀表".into()],
            asset_refs: vec![],
            reference_intent: None,
            director_note: None,
        },
    ]
}

pub(crate) fn seed_storyboard_rev1(
    proj_dir: &std::path::Path,
    comm: &super::ShortFilmCommission,
    script: &super::ShortFilmScriptRevision,
    shots: Vec<FilmStoryboardShot>,
) -> ShortFilmStoryboardRevision {
    let title = script.title.clone();
    let plan = "压缩开场寒暄，把信息交给怀表指针。".to_string();
    let sha = storyboard_content_sha256(&title, &plan, &shots);
    let doc = ShortFilmStoryboardRevision {
        storyboard_rev: 1,
        title,
        director_plan: plan,
        total_duration_sec: compute_total_duration_sec(&shots),
        core_assets: None,
        asset_roster: compute_asset_roster(&shots),
        lint_warnings: lint_storyboard(&shots, comm),
        shots,
        raw_text: "{}".into(),
        parse_warnings: vec![],
        content_sha256: sha,
        origin: "llm_director".into(),
        edited_by_user: false,
        source_anchor: ProductionSourceAnchor {
            source_kind: script.source_anchor.source_kind.clone(),
            commission_rev: comm.revision,
            commission_hash: comm.commission_hash.clone(),
            selection_id: script.source_anchor.selection_id.clone(),
            selection_content_sha256: script.source_anchor.selection_content_sha256.clone(),
            brief_rev: None,
            brief_hash: None,
            script_rev: Some(script.script_rev),
            script_content_sha256: Some(script.content_sha256.clone()),
        },
        parent_storyboard_rev: None,
        note: None,
        created_at: "2027-01-01T00:00:00Z".into(),
        stale_branch: false,
        stale_reason: None,
        telemetry: None,
    };
    atomic_write_json(
        &prod_root(proj_dir).join("storyboards").join("rev_0001.json"),
        &serde_json::to_value(&doc).unwrap(),
    )
    .unwrap();
    let manifest = ProductionManifest {
        schema_version: "nw-short-film-prod/1.0".into(),
        active_script_rev: Some(script.script_rev),
        active_storyboard_rev: Some(1),
        updated_at: "2027-01-01T00:00:00Z".into(),
    };
    atomic_write_json(
        &prod_root(proj_dir).join("manifest.json"),
        &serde_json::to_value(&manifest).unwrap(),
    )
    .unwrap();
    doc
}

#[test]
fn import_script_edit_restore_and_locked_delivery_snapshot_end_to_end() {
    let ws = temp_ws("p0-prod-e2e");
    let sf = init_basic(&ws, "sf_prod", None);
    let comm = sf.latest_commission.clone().unwrap();
    let proj_dir = ws.join("projects").join("sf_prod");

    // 1. 直接导入已有剧本（不要求选稿，保留原始字节，绝不写 ch_001.md）
    let raw_script = "  《慢两分钟》\n\n第一场 内景 修表铺 夜\n老周擦亮表盖。\n  ";
    let st1 = import_film_script(
        &ws,
        ImportFilmScriptInput {
            slug: "sf_prod".into(),
            title: "慢两分钟".into(),
            script_text: raw_script.into(),
            note: Some("用户现成剧本".into()),
            expected_active_script_rev: None,
            expected_commission_rev: Some(comm.revision),
        },
    )
    .unwrap();
    let sc1 = st1.active_script.as_ref().unwrap();
    assert_eq!(sc1.script_rev, 1);
    assert_eq!(sc1.script_text, raw_script);
    assert!(!st1.staleness.has_any());
    assert!(!proj_dir.join("chapters").join("ch_001.md").exists());

    // 2. 手改剧本：乐观锁不匹配拒绝；匹配时追加 rev 2，保留 rev 1
    assert!(save_film_script(
        &ws,
        SaveFilmScriptInput {
            slug: "sf_prod".into(),
            title: "慢两分钟".into(),
            script_text: "改动".into(),
            guard: ProductionRevisionGuard {
                expected_rev: 1,
                expected_content_sha256: "wrong-sha".into(),
            },
            note: None,
        },
    )
    .is_err());

    let st2 = save_film_script(
        &ws,
        SaveFilmScriptInput {
            slug: "sf_prod".into(),
            title: "慢两分钟".into(),
            script_text: "《慢两分钟》\n第一场 改写后正文。".into(),
            guard: ProductionRevisionGuard {
                expected_rev: 1,
                expected_content_sha256: sc1.content_sha256.clone(),
            },
            note: Some("收紧开场".into()),
        },
    )
    .unwrap();
    assert_eq!(st2.active_script.as_ref().unwrap().script_rev, 2);
    assert_eq!(st2.script_revisions.len(), 2);

    // 3. 恢复历史 rev 1 产生新 rev 3，永不删除 rev 2
    let st3 = restore_film_production(
        &ws,
        RestoreFilmProductionInput {
            slug: "sf_prod".into(),
            target_kind: "script".into(),
            target_rev: 1,
            note: None,
        },
    )
    .unwrap();
    let sc3 = st3.active_script.as_ref().unwrap();
    assert_eq!(sc3.script_rev, 3);
    assert_eq!(sc3.script_text, raw_script);

    // 4. 挂入分镜 rev 1，手改分镜保存为 rev 2（带红灯不阻断保存）
    let sb1 = seed_storyboard_rev1(&proj_dir, &comm, sc3, sample_shots());
    let mut edited_shots = sb1.shots.clone();
    edited_shots[0].dialogue[0].line = "今天店里提前打烊，但你这块表我还是帮你调好再走吧，路上慢点注意安全别着急。".into();
    let st_sb2 = save_film_storyboard(
        &ws,
        SaveFilmStoryboardInput {
            slug: "sf_prod".into(),
            title: sb1.title.clone(),
            director_plan: sb1.director_plan.clone(),
            core_assets: None,
            shots: edited_shots,
            guard: ProductionRevisionGuard {
                expected_rev: 1,
                expected_content_sha256: sb1.content_sha256.clone(),
            },
            note: Some("加长一句台词".into()),
        },
    )
    .unwrap();
    let sb2 = st_sb2.active_storyboard.as_ref().unwrap();
    assert_eq!(sb2.storyboard_rev, 2);
    assert!(sb2.lint_warnings.iter().any(|w| w.code == "dialogue_rate_overload"));

    // 5. Codex 交付快照接口：锁内与自动加锁均可正常读取，版本校验严格
    let snap = load_verified_delivery_snapshot(
        &ws,
        "sf_prod",
        &FilmDeliveryVerifyInput {
            expected_commission_rev: Some(comm.revision),
            expected_script_rev: Some(3),
            expected_storyboard_rev: Some(2),
            require_storyboard: true,
            allow_stale: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(snap.script.script_rev, 3);
    assert_eq!(snap.storyboard.as_ref().unwrap().storyboard_rev, 2);
    assert_eq!(snap.storyboard.as_ref().unwrap().asset_roster.characters, vec!["老周".to_string()]);

    let locked_snap = with_project_lock(&proj_dir, || {
        load_verified_delivery_snapshot_locked(&proj_dir, "sf_prod", &FilmDeliveryVerifyInput::default())
    })
    .unwrap();
    assert_eq!(locked_snap.project_title, "慢两分钟");

    // 6. 上游委托升版后：默认 allow_stale=false 拒绝导出，allow_stale=true 显式放行并带过期理由
    let _ = save_commission_revision(
        &ws,
        SaveShortFilmCommissionInput {
            slug: "sf_prod".into(),
            expected_rev: comm.revision,
            title: Some(comm.title.clone()),
            raw_request: "改成白天修表铺的新要求".into(),
            materials: vec![],
            auth_scope: comm.auth_scope,
            delivery_goal: comm.delivery_goal,
            target_duration_sec: comm.target_duration_sec,
            duration_mode: comm.duration_mode,
            sound: comm.sound.clone(),
            constraints: Some(comm.constraints.clone()),
            enabled_skill_ids: comm.enabled_skill_ids.clone(),
            content_language: Some(comm.content_language.clone()),
            sync_latest_brief: false,
            expected_brief_rev: None,
        },
    )
    .unwrap();
    assert!(load_verified_delivery_snapshot(&ws, "sf_prod", &FilmDeliveryVerifyInput::default()).is_err());
    let forced = load_verified_delivery_snapshot(
        &ws,
        "sf_prod",
        &FilmDeliveryVerifyInput {
            allow_stale: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(forced.staleness.has_any());

    // 7. 磁盘被外部篡改时严格拒读
    let bad_path = prod_root(&proj_dir).join("storyboards").join("rev_0002.json");
    let tampered = fs::read_to_string(&bad_path).unwrap().replace("修表铺", "被篡改地点");
    fs::write(&bad_path, tampered).unwrap();
    assert!(get_film_production_state(&ws, "sf_prod").is_err());

    clean_ws(&ws);
}
