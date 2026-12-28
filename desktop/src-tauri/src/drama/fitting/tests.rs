//! 隔离测试，不触发真实模型。
use super::super::{ip_story_assets, ip_vault_ops};
use super::*;
use crate::novel::storage::atomic_write_json;
use std::collections::BTreeMap;

struct Sandbox(PathBuf);
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn sample() -> Sandbox {
    let t = Sandbox(std::env::temp_dir().join(format!("nw-fitting-{}", id())));
    fs::create_dir_all(t.0.join("projects/book/drama")).unwrap();
    t
}
fn image() -> Vec<u8> {
    let mut buf = std::io::Cursor::new(vec![]);
    image::DynamicImage::new_rgb8(4, 5)
        .write_to(&mut buf, image::ImageFormat::Png)
        .unwrap();
    buf.into_inner()
}
fn target(work: &Path, slug: &str, ip: &str, key: &str) -> Action {
    let mut a = Action {
        slug: slug.into(),
        ip_id: ip.into(),
        key: key.into(),
        op: "view".into(),
        ..Default::default()
    };
    a.version = Room::open(work, &a).unwrap().version;
    a
}
fn verify(work: &Path, profile: &str, lead: &str) {
    let root = work.join("projects");
    let d = root.join("book/drama");
    let vault = ip_vault::list_ip_profiles(work).unwrap();
    let mascot = &vault
        .iter()
        .find(|ip| ip.id == profile)
        .unwrap()
        .members[0];
    assert!(mascot.is_non_human);
    let frozen = serde_json::to_vec(&vault).unwrap();
    assert_eq!(
        frozen,
        serde_json::to_vec(&ip_vault::list_ip_profiles(work).unwrap()).unwrap()
    );
    let mut a = target(work, "", profile, &format!("member-{}", mascot.id));
    a.op = "upload".into();
    a.data = STANDARD.encode(image());
    let v = operate(
        work,
        Action {
            data: a.data.clone(),
            ..copy_action(&a)
        },
    )
    .unwrap();
    a.candidate = v.as_str().unwrap().into();
    let old = Room::open(work, &a).unwrap();
    a.op = "lock".into();
    old.publish(work, &a).unwrap();
    assert!(Room::open(work, &a).is_err());
    let mut export = target(work, "", profile, &a.key);
    export.op = "export".into();
    let result = operate(work, export).unwrap();
    let out = Path::new(result.as_str().unwrap());
    assert!(out.join("01-portrait.png").exists());
    assert!(out.join("演员资料.txt").exists());
    let original = bytes(&d.join("styled_assets.json")).unwrap();
    let voice = bytes(&d.join("voice_casting.json")).unwrap();
    let sign = |name: &str| {
        ip_vault_ops::sign(
            work,
            "book",
            "char-001",
            None,
            name,
            "先迟疑再礼貌微笑",
            true,
            true,
        )
        .unwrap()
    };
    let signed = sign("试用艺名");
    let actor = &signed[0].members[0];
    assert_eq!(actor.name, lead);
    assert_eq!(actor.stage_name, "试用艺名");
    assert_ne!(actor.actor_id, mascot.actor_id);
    assert_eq!(sign("重复")[0].members[0].actor_id, actor.actor_id);
    assert_eq!(sign("重复").len(), signed.len());
    assert_eq!(original, bytes(&d.join("styled_assets.json")).unwrap());
    assert_eq!(voice, bytes(&d.join("voice_casting.json")).unwrap());
    let mut ip = signed[0].clone();
    ip.members[0].ref_image_rel = ip_vault::list_ip_profiles(work)
        .unwrap()
        .iter()
        .find(|ip| ip.id == profile)
        .unwrap()
        .members[0]
        .ref_image_rel
        .clone();
    let mut roles = BTreeMap::new();
    roles.insert(actor.id.clone(), "顾青".to_string());
    casting::project_cast(&mut ip, &roles).unwrap();
    let new = root.join("play");
    fs::create_dir_all(new.join("drama")).unwrap();
    let (mut styled, mut voices) = ip_story_assets::build_seeded_assets(
        &root,
        &new,
        &ip,
        &[&ip.members[0]],
        &[],
        &[],
        &[],
        "primary",
        "",
        &roles,
    );
    for doc in [&styled, &voices] {
        assert!(!doc.to_string().contains(lead));
        assert!(!doc.to_string().contains("试用艺名"));
    }
    let mut row = styled["character_sheets"][0].clone();
    row["asset_id"] = json!("char-002");
    row["name"] = json!("顾舟");
    styled["character_sheets"].as_array_mut().unwrap().push(row);
    voices["characters"]
        .as_array_mut()
        .unwrap()
        .push(json!({"character_id":"char-002","name":"顾舟"}));
    let nd = new.join("drama");
    atomic_write_json(&nd.join("styled_assets.json"), &styled).unwrap();
    atomic_write_json(&nd.join("voice_casting.json"), &voices).unwrap();
    casting::save_initial(&root, &nd, &[&ip.members[0]], &styled, &roles).unwrap();
    assert!(!nd.join("reference_images/char-001.png").exists());
    let first = target(work, "play", "", "char-001");
    let room = Room::open(work, &first).unwrap();
    assert!(room.card().pin.is_none() && room.image("actor").is_ok());
    let mut b = target(work, "play", "", "char-002");
    b.op = "cast".into();
    b.actor = actor.actor_id.clone();
    b.voice = if actor.voice_audio_rel.is_some() {
        "actor"
    } else {
        "keep"
    }
    .into();
    let mut accidental = target(work, "play", "", "char-002");
    accidental.op = "cast".into();
    accidental.actor = actor.actor_id.clone();
    accidental.voice = "keep".into();
    assert!(operate(work, accidental).is_err());
    assert_eq!(casting::read(&nd).unwrap().len(), 1);
    b.double_role = true;
    operate(work, b).unwrap();
    let cast = casting::read(&nd).unwrap();
    assert_eq!(cast["char-001"].actor_id, cast["char-002"].actor_id);
    assert_ne!(cast["char-001"].revision, cast["char-002"].revision);
    let advice = casting::directions(&new, &styled).unwrap();
    assert!(
        advice.contains("顾舟")
            && advice.contains("微笑")
            && !advice.contains("试用艺名")
            && !advice.contains(lead)
    );
    let mut renamed = signed[0].clone();
    renamed.members[0].stage_name = "第二艺名".into();
    let updated = ip_vault::save_ip_profile(work, renamed).unwrap();
    assert_eq!(updated[0].members[0].actor_id, actor.actor_id);
    assert_eq!(
        casting::read(&nd).unwrap()["char-001"].stage_name,
        "试用艺名"
    );
    let mut variant = target(work, "book", "", "char-001__outfit-01");
    let room = Room::open(work, &variant).unwrap();
    variant.candidate = room
        .store(&image(), "测试", "")
        .unwrap()
        .as_str()
        .unwrap()
        .into();
    variant.op = "lock".into();
    operate(work, variant).unwrap();
    assert!(d.join("reference_images/char-001__outfit-01.png").exists());
    assert_eq!(original, bytes(&d.join("styled_assets.json")).unwrap());
    assert_eq!(voice, bytes(&d.join("voice_casting.json")).unwrap());
}
fn copy_action(a: &Action) -> Action {
    Action {
        key: a.key.clone(),
        version: a.version.clone(),
        ip_id: a.ip_id.clone(),
        op: a.op.clone(),
        ..Default::default()
    }
}
#[test]
fn legacy_actor_and_role() {
    let t = sample();
    let p = t.0.join("projects");
    atomic_write_json(
        &p.join(".ip_vault.json"),
        &json!({"ips":[{"id":"pico-family","members":[{"id":"mem-01","name":"皮可","isNonHuman":true}]}]}),
    )
    .unwrap();
    let d = p.join("book/drama");
    atomic_write_json(
        &d.join("styled_assets.json"),
        &json!({"character_sheets":[{"name":"江远山","asset_id":"char-001","outfit_variants":[{"variant_name":"外衣"}]}]}),
    )
    .unwrap();
    atomic_write_json(&d.join("voice_casting.json"), &json!({"characters":[]})).unwrap();
    verify(&t.0, "pico-family", "江远山");
}

#[test]
#[ignore = "需要本地作品，仅读取源文件，所有变更在临时目录"]
fn local_cast_and_export() {
    let profile = std::env::var("NW_TEST_IP_ID").expect("NW_TEST_IP_ID");
    let slug = std::env::var("NW_TEST_BOOK").expect("NW_TEST_BOOK");
    let lead = std::env::var("NW_TEST_LEAD").expect("NW_TEST_LEAD");
    let t = sample();
    let p = t.0.join("projects");
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../projects");
    let ip = ip_vault::read_profiles(&src)
        .unwrap()
        .into_iter()
        .find(|p| p.id == profile)
        .unwrap();
    for m in &ip.members {
        for rel in [&m.ref_image_rel, &m.alt_ref_image_rel, &m.voice_audio_rel]
            .into_iter()
            .flatten()
        {
            fs::create_dir_all(p.join(".ip_vault_media")).unwrap();
            fs::copy(src.join(rel), p.join(rel)).unwrap();
        }
    }
    ip_vault::write_profiles(&p, &[ip]).unwrap();
    let book = src.join(slug);
    for f in [
        "story_bible.json",
        "drama/styled_assets.json",
        "drama/voice_casting.json",
        "drama/drama_pack.json",
        "drama/voices/char-001_breeze_ref.wav",
        "chapters/ch_001.md",
    ] {
        let out = p.join("book").join(f);
        fs::create_dir_all(out.parent().unwrap()).unwrap();
        fs::copy(book.join(f), out).unwrap();
    }
    verify(&t.0, &profile, &lead);
    let v = object(&p.join("play/drama/voice_casting.json")).unwrap();
    assert_ne!(
        v["characters"][0]["local_reference_audio"]["rel_path"],
        v["characters"][1]["local_reference_audio"]["rel_path"]
    );
    let receipt =
        crate::files::project_archive::export_ai_canvas_bundle(&t.0, "book", None).unwrap();
    assert!(receipt.aicanvas_bytes > 0 && receipt.aicassets_bytes > 0);
    let archive = fs::File::open(receipt.aicassets_path).unwrap();
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    let mut found = false;
    for entry in tar.entries().unwrap() {
        let mut e = entry.unwrap();
        if e.path().unwrap().extension().is_some_and(|x| x == "json") {
            let mut s = String::new();
            std::io::Read::read_to_string(&mut e, &mut s).unwrap();
            assert!(!s.contains("试用艺名"));
            found |= s.contains("char-001__outfit-01") && s.contains(lead.as_str());
        }
    }
    assert!(found);
    let mut a = target(&t.0, "book", "", "char-001");
    a.op = "cast".into();
    a.actor = ip_vault::list_ip_profiles(&t.0).unwrap()[0].members[0]
        .actor_id
        .clone();
    a.voice = "keep".into();
    operate(&t.0, a).unwrap();
    crate::files::general_export::export_general_standard_pack(&t.0, "book", Default::default())
        .unwrap();
    let sheet = p.join("book/exports/standard_pack/03_设定与角色参考声纹库/演员表.txt");
    assert_eq!(fs::read_to_string(&sheet).unwrap(), format!("第二艺名 饰 {lead}"));
    let mut release = target(&t.0, "book", "", "char-001");
    release.op = "release".into();
    operate(&t.0, release).unwrap();
    crate::files::general_export::export_general_standard_pack(&t.0, "book", Default::default())
        .unwrap();
    assert_eq!(fs::read_to_string(sheet).unwrap(), "");
}

mod history_and_providers;
