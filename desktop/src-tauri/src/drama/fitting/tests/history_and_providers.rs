//! 定妆历史与供应商配置隔离回归。
use super::*;

#[test]
fn shared_history_isolated_from_render_tasks_and_stale_edits() {
    let t = sample();
    let d = t.0.join("projects/book/drama");
    atomic_write_json(
        &d.join("styled_assets.json"),
        &json!({"character_sheets":[{"name":"江远山","asset_id":"char-001"}]}),
    )
    .unwrap();
    let refs = folder(&d, "reference_images").unwrap();
    let renders = folder(&d, "renders").unwrap();
    let files = folder(&renders, "images").unwrap();
    let candidate = files.join("v1.png");
    fs::write(&candidate, image()).unwrap();
    let state = json!({"tasks":{"other":{"status":"running"}},"image_history":{"char-001":[{"rel_path":"renders/images/v1.png"}]}});
    atomic_write_json(&renders.join("render_state.json"), &state).unwrap();
    let mut a = target(&t.0, "book", "", "char-001");
    a.op = "lock".into();
    let r = Room::open(&t.0, &a).unwrap();
    a.candidate = r.candidates().unwrap()[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let first = refs.join("char-001.jpg");
    image::DynamicImage::new_rgb8(5, 6).save(&first).unwrap();
    let original = bytes(&first).unwrap();
    assert!(r.publish(&t.0, &a).is_err());
    assert!(first.exists());
    a.version = target(&t.0, "book", "", "char-001").version;
    let r = Room::open(&t.0, &a).unwrap();
    r.publish(&t.0, &a).unwrap();
    assert!(!first.exists());
    assert_eq!(
        bytes(&r.history.join(format!("{}.jpg", digest(&original)))).unwrap(),
        original
    );
    assert_eq!(bytes(&refs.join("char-001.png")).unwrap(), image());
    assert_eq!(r.candidates().unwrap().len(), 2);
    assert_eq!(object(&renders.join("render_state.json")).unwrap(), state);
    assert!(r.image("../../book").is_err());
}

#[test]
fn credentials_never_reach_view() {
    let t = sample();
    let work = t.0.join("Studio");
    let d = work.join("projects/book/drama");
    fs::create_dir_all(&d).unwrap();
    atomic_write_json(
        &d.join("styled_assets.json"),
        &json!({"character_sheets":[{"name":"江远山","asset_id":"char-001"}]}),
    )
    .unwrap();
    let dir = folder(&t.0, "NovelWriter-RenderLab").unwrap();
    let path = dir.join(".renderlab_settings.json");
    let p = json!({"base_url":"https://api.cccapi.cn/v1","adapter":"openai_image","api_key":"test-secret"});
    atomic_write_json(&path, &json!({"image_providers":[p]})).unwrap();
    let a = target(&work, "book", "", "char-001");
    let v = operate(&work, a).unwrap().to_string();
    assert!(v.contains("local-renderlab") && !v.contains("test-secret"));
    assert_eq!(
        providers::key(&work, "local-renderlab").unwrap(),
        "test-secret"
    );
    atomic_write_json(&path, &json!({"image_providers":[p,p]})).unwrap();
    assert!(providers::key(&work, "local-renderlab").is_err());
    assert!(providers::key(&work, "arbitrary").is_err());
}
