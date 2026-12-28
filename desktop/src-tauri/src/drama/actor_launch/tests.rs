//! Offline invitation regression tests.

use super::*;
use crate::drama::fitting::{operate, Action};
use std::{fs, path::PathBuf};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn sample() -> Fixture {
    let t = Fixture(std::env::temp_dir().join(format!("nw-cast-{}", uuid::Uuid::new_v4())));
    let p = t.0.join("projects");
    fs::create_dir_all(p.join("book/drama")).unwrap();
    atomic_write_json(
        &p.join(".ip_vault.json"),
        &json!({"ips":[{
            "id":"team","name":"班底","worldHook":"旧世界",
            "members":[{"actorId":"a","id":"x","stageName":"Pico","name":"皮可","isNonHuman":true},
                {"actorId":"b","id":"y","stageName":"Pico","name":"江远山","sourceSlug":"book",
                 "sourceRoleId":"char-001","performance":"手藏身后","voicePrompt":"特殊声音"}]
        }]}),
    )
    .unwrap();
    atomic_write_json(
        &p.join("book/story_bible.json"),
        &json!({"characters":[
            {"name":"江远山","origin_and_backstory":"灯塔旧事"},
            {"name":"阿青","speech_style":"常用短句","vivid_traits":"爱转钥匙","origin_and_backstory":"曾经守夜"}
        ]}),
    )
    .unwrap();
    t
}

fn invite(write: bool) -> Option<Invitation> {
    serde_json::from_value(
        json!({"actorId":"b","stageName":"冒名","writeForActor":write,
            "direction":"先听完再回答"}),
    )
    .unwrap()
}

#[test]
fn cast_only_is_invisible_to_writer() {
    let t = sample();
    let mut only = invite(false);
    assert_eq!(prepare(&t.0, "new", &mut only).unwrap(), "");
    assert!(only.as_ref().unwrap().actors[0].direction.is_empty());
    assert_eq!(only.as_ref().unwrap().actors[0].stage_name, "Pico");
    assert_eq!(restore(&json!({"launchCast":only})).unwrap(), only);
    assert_eq!(restore(&json!({})).unwrap(), None);
    let brief = prepare(&t.0, "new", &mut invite(true)).unwrap();
    assert!(brief.contains("先听完再回答"));
    for s in ["Pico", "旧世界", "江远山", "特殊声音", "手藏身后"] {
        assert!(!brief.contains(s));
    }
    only.as_mut().unwrap().actors[0].actor_id = "absent".into();
    assert!(prepare(&t.0, "new", &mut only).is_err());
}

#[test]
fn same_name_source_and_invite_are_not_bookings() {
    let t = sample();
    let projects = t.0.join("projects");
    let mut ips = ip_vault::read_profiles(&projects).unwrap();
    ips[0].members[1].source_slug = "another".into();
    ip_vault::write_profiles(&projects, &ips).unwrap();
    let p = t.0.join("projects/book");
    let d = p.join("drama");
    let original = fs::read(p.join("story_bible.json")).unwrap();
    let mut i = invite(false);
    prepare(&t.0, "new", &mut i).unwrap();
    save(&p, &i).unwrap();
    assert!(dismiss(&t.0, "book", "a", false).is_err());
    let before = show(&t.0, "book").unwrap();
    assert_eq!(before["pending"]["actors"][0]["actorId"], "b");
    assert!(before["roles"][0]["actorId"].is_null());
    assert!(!d.join("casting.json").exists());
    let view = operate(
        &t.0,
        Action {
            slug: "book".into(),
            key: "char-002".into(),
            op: "view".into(),
            ..Default::default()
        },
    )
    .unwrap();
    operate(
        &t.0,
        Action {
            slug: "book".into(),
            key: "char-002".into(),
            op: "cast".into(),
            version: view["version"].as_str().unwrap().into(),
            actor: "b".into(),
            voice: "keep".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let after = show(&t.0, "book").unwrap();
    assert!(after["pending"].is_null());
    assert!(after["roles"][0]["actorId"].is_null());
    assert_eq!(after["roles"][1]["actorId"], "b");
    assert_eq!(after["roles"][1]["name"], "阿青");
    assert_eq!(original, fs::read(p.join("story_bible.json")).unwrap());
    assert!(!d.join("voice_casting.json").exists());
    let text = casting::directions(&p, &assets(&d).unwrap()).unwrap();
    assert!(text.contains("阿青") && text.contains("手藏身后") && !text.contains("Pico"));
    atomic_write_json(
        &d.join("styled_assets.json"),
        &json!({"character_sheets":[{"asset_id":"char-002","name":"别名"}]}),
    )
    .unwrap();
    assert_eq!(show(&t.0, "book").unwrap()["roles"][0]["review"], true);
    assert!(casting::directions(&p, &assets(&d).unwrap()).is_err());
}

#[test]
fn draft_and_world_are_separate_from_credits() {
    let t = sample();
    let p = t.0.join("projects/idea");
    fs::create_dir_all(&p).unwrap();
    atomic_write_json(&p.join("project.json"), &json!({"ip_id":"team"})).unwrap();
    atomic_write_json(
        &p.join("premise_session.json"),
        &json!({"launchCast":invite(false)}),
    )
    .unwrap();
    let row = show(&t.0, "idea").unwrap();
    assert_eq!(row["pending"]["actors"][0]["actorId"], "b");
    assert_eq!(row["ipId"], "team");
    assert_eq!(row["draft"], true);
    assert_eq!(row["roles"], json!([]));
    assert!(!p.join("drama").exists());
}

#[test]
fn roster_is_independent_of_world_and_other_actors() {
    let t = sample();
    let p = t.0.join("projects");
    let mut ips = ip_vault::read_profiles(&p).unwrap();
    let mut other = ips[0].clone();
    other.id = "other".into();
    other.members = vec![ips[0].members.remove(0)];
    ips.push(other);
    ip_vault::write_profiles(&p, &ips).unwrap();
    let b = json!({"actorId":"b","stageName":"B","writeForActor":true,"direction":"只靠动作表达"});
    let a = json!({"actorId":"a","stageName":"A","writeForActor":false,"direction":"错误的戏路"});
    let mut selected = serde_json::from_value(json!({"actors":[a,b]})).unwrap();
    let brief = prepare(&t.0, "new", &mut selected).unwrap();
    assert!(
        brief.contains("只靠动作表达")
            && !brief.contains("错误的戏路")
            && !brief.contains("旧世界")
    );
    let mut dup = serde_json::from_value(json!({"actors":[a,a]})).unwrap();
    assert!(prepare(&t.0, "new", &mut dup).is_err());
    save(&p.join("book"), &selected).unwrap();
    dismiss(&t.0, "book", "a", true).unwrap();
    let left = current(&p.join("book")).unwrap();
    assert_eq!(left.actors.len(), 1);
    assert_eq!(left.actors[0].actor_id, "b");
    let mut world = serde_json::from_value(
        json!({"actors":[a],"world":{"ipId":"team","name":"班底","hook":"旧世界"}}),
    )
    .unwrap();
    assert!(prepare(&t.0, "new", &mut world).unwrap().contains("旧世界"));
}

#[test]
fn draft_changes_only_invalidate_creative_edits() {
    let t = sample();
    let p = t.0.join("projects/draft");
    fs::create_dir_all(&p).unwrap();
    let kind = "premise_session.json";
    let f = p.join(kind);
    atomic_write_json(&f, &json!({"cards_pack":{"saved":true}})).unwrap();
    let plan = save_draft(&t.0, "draft", kind, None, invite(false)).unwrap();
    assert_eq!(restore(&object(&f).unwrap()).unwrap(), plan);
    assert!(save_draft(&t.0, "draft", kind, None, None).is_err());
    save_draft(&t.0, "draft", kind, plan, invite(true)).unwrap();
    let s = object(&f).unwrap();
    assert!(restore(&s).is_err());
    assert_eq!(s["cards_pack"]["saved"], true);
    assert!(save_draft(&t.0, "draft", "../other", None, None).is_err());
}

#[test]
fn broken_projects_are_isolated() {
    let t = sample();
    let f = t.0.join("projects/book/drama/casting.json");
    fs::write(&f, b"{").unwrap();
    fs::create_dir_all(t.0.join("projects/other")).unwrap();
    let rows = directory(&t.0, &["book".into(), "../book".into(), "other".into()]);
    assert!(rows[0]["error"].is_string() && rows[1]["error"].is_string());
    assert_eq!(rows[2]["production"], false);
    assert_eq!(fs::read(f).unwrap(), b"{");
}

#[test]
fn collect_and_sign_are_independent_and_repeatable() {
    let t = sample();
    let p = t.0.join("projects/book");
    let old = fs::read(p.join("story_bible.json")).unwrap();
    let signed =
        crate::drama::ip_vault_ops::promote_character_to_ip(&t.0, "book", "char-002", None)
            .unwrap();
    assert!(signed[0].actor_only);
    assert!(signed.iter().all(|p| p.source_project.is_empty()));
    let id = signed[0].members[0].actor_id.clone();
    let v = collection::collect(&t.0, "book", "作品").unwrap();
    let ip = v[0].id.clone();
    assert_eq!(v[0].source_project, "book");
    assert!(v[0].members.is_empty());
    let v = collection::collect(&t.0, "book", "同一作品").unwrap();
    assert_eq!(v.len(), 3);
    let merged = collection::for_story(v, &ip).unwrap();
    assert_eq!(merged.members.len(), 1);
    assert_eq!(merged.members[0].actor_id, id);
    assert_eq!(fs::read(p.join("story_bible.json")).unwrap(), old);
    assert!(!p.join("drama/casting.json").exists());
}

#[test]
fn guest_scope_identity_and_collisions() {
    let t = sample();
    let p = t.0.join("projects/book");
    fs::create_dir_all(p.join("chapters")).unwrap();
    fs::write(p.join("chapters/ch_001.md"), "第一章").unwrap();
    let book = |id: &str, role: &str, original: bool, cancel: bool| {
        guest::update(&t.0,"book",
        serde_json::from_value(json!({"actorId":id,"role":role,"original":original,"note":"问路","episode":2,"cancel":cancel})).unwrap())
    };
    assert!(prepare(&t.0, "book", &mut invite(false)).is_err());
    assert!(book("b", "访客", false, false).is_err());
    assert!(book("a", "江远山", false, false).is_err());
    assert!(book("a", "客人", false, false).is_ok());
    assert!(book("a", "店员", false, false).is_err());
    assert_eq!(guest::brief(&p, 1).unwrap(), "");
    let text = guest::brief(&p, 2).unwrap();
    assert!(
        text.contains("客人")
            && text.contains("问路")
            && !text.contains("皮可")
            && !text.contains("Pico")
    );
    assert!(guest::for_episode(&p, 2, "", "另一个人").is_err());
    assert_eq!(guest::for_episode(&p, 2, "", "客人问路").unwrap(), text);
    assert_eq!(guest::for_episode(&p, 3, "普通", "").unwrap(), "普通");
    book("a", "", false, true).unwrap();
    book("a", "伪造", true, false).unwrap();
    let text = guest::brief(&p, 2).unwrap();
    assert!(text.contains("皮可") && !text.contains("伪造"));
    fs::write(p.join("chapters/ch_002.md"), "皮可来问路").unwrap();
    assert!(book("a", "", false, true).is_err());
    assert!(book("a", "", true, false).is_err());
    assert!(!p.join("drama/casting.json").exists());
    assert!(!p.join("drama/voice_casting.json").exists());
}

#[test]
fn cannot_assign_source_actor_to_another_original_role() {
    let t = sample();
    let p = t.0.join("projects/book");
    assert!(prepare(&t.0, "book", &mut invite(false)).is_err());
    let view = operate(
        &t.0,
        Action {
            slug: "book".into(),
            key: "char-002".into(),
            op: "view".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let result = operate(
        &t.0,
        Action {
            slug: "book".into(),
            key: "char-002".into(),
            op: "cast".into(),
            version: view["version"].as_str().unwrap().into(),
            actor: "b".into(),
            voice: "keep".into(),
            double_role: true,
            ..Default::default()
        },
    );
    assert!(result.is_err());
    assert!(!p.join("drama/casting.json").exists());
}

#[test]
fn original_is_a_role_not_a_stage_name() {
    let t = sample();
    let p = t.0.join("projects/book");
    let cast = |role: Value| -> Option<Invitation> {
        serde_json::from_value(json!({"actors":[{"actorId":"a","stageName":"A",
            "writeForActor":false,"direction":"","originalRole":role}]})).unwrap()
    };
    let origin = json!({"ipId":"team","memberId":"x","name":"皮可","identity":"伪造"});
    let mut plan = cast(origin.clone());
    let brief = prepare(&t.0,"new",&mut plan).unwrap();
    assert!(brief.contains("皮可") && !brief.contains("Pico") && !brief.contains("伪造"));
    assert!(restore(&json!({"launchCast":plan,"draftCast":cast(Value::Null)})).is_err());
    let credit = json!({"slug":"book","assetId":"char-002","name":"阿青"});
    assert!(prepare(&t.0,"new",&mut cast(credit.clone())).is_err());
    atomic_write_json(&p.join("drama/styled_assets.json"), &json!({"character_sheets":[
        {"name":"阿青","asset_id":"char-002","role":"博物馆保安"}]})).unwrap();
    atomic_write_json(&p.join("drama/casting.json"), &json!({"char-002":{
        "actorId":"a","roleName":"阿青","stageName":"Pico"}})).unwrap();
    let mut picked = cast(credit.clone());
    let story = prepare(&t.0,"new",&mut picked).unwrap();
    let wire = json!(picked);
    let role = &wire["actors"][0]["originalRole"];
    assert!(role.get("ipId").is_none() && role["assetId"]=="char-002");
    assert!(json!(plan)["actors"][0]["originalRole"].get("slug").is_none());
    assert_eq!(restore(&json!({"launchCast":wire})).unwrap(), picked);
    let mut other = wire.clone();
    other["actors"][0]["originalRole"]["slug"] = json!("another-book");
    assert!(restore(&json!({"launchCast":wire,"draftCast":other})).is_err());
    assert!(story.contains("常用短句") && story.contains("曾经守夜") && story.contains("爱转钥匙"));
    assert!(!story.contains("灯塔旧事"));
    assert!(prepare(&t.0,"new",&mut invite(false)).unwrap().is_empty());
    assert!(story.contains("阿青") && story.contains("博物馆保安") && !story.contains("皮可"));
    let target = t.0.join("projects/other");
    fs::create_dir_all(target.join("chapters")).unwrap();
    fs::write(target.join("chapters/ch_001.md"),"开场").unwrap();
    atomic_write_json(&target.join("story_bible.json"), &json!({})).unwrap();
    let book = |actor:&str| guest::update(&t.0,"other",serde_json::from_value(json!({
        "actorId":actor,"episode":2,"role":"阿青","original":true,"originalRole":credit,
        "note":"","cancel":false})).unwrap());
    assert!(book("b").is_err());
    assert!(book("a").is_ok());
    assert!(guest::brief(&target,2).unwrap().contains("博物馆保安"));
    assert!(guest::brief(&target,3).unwrap().is_empty());
}
