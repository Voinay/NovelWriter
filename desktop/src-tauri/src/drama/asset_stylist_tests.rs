//! 美术资产卡与角色材质回归测试。
use super::*;

#[test]
fn test_realman_texture_applies_to_live_action_only() {
    let raw_c = json!({"name": "陆拾", "appearance": "略带黑眼圈的青年"});
    let live_card = build_character_card("char-001", &raw_c, "实拍35mm胶片质感");
    assert!(live_card["primary_sheet_prompt"]
        .as_str()
        .unwrap()
        .contains("真实皮肤毛孔"));

    let anime_card = build_character_card("char-001", &raw_c, "现代日漫2D赛璐璐风格");
    assert!(!anime_card["primary_sheet_prompt"]
        .as_str()
        .unwrap()
        .contains("真实皮肤毛孔"));

    let live_prop = build_prop_card(
        "prop-001",
        &json!({"name": "旧保温杯", "description": "掉漆不锈钢"}),
        "实拍写实",
    );
    assert!(live_prop["image_generation_prompt"]
        .as_str()
        .unwrap()
        .contains("边角划痕"));
    let ink_scene = build_scene_card(
        "scene-001",
        &json!({"name": "竹林茶寮", "spatial_notes": "木桌石阶"}),
        "东方水墨国漫风",
    );
    assert!(!ink_scene["four_view_prompt"]
        .as_str()
        .unwrap()
        .contains("洁净样板间CG感"));
    assert_eq!(ink_scene["aspect_ratio"], "16:9");
    assert_eq!(ink_scene["plate_aspect_ratio"], "9:16");
    assert!(ink_scene["master_plate_prompt"]
        .as_str()
        .unwrap()
        .contains("9:16单幅满画幅"));
}
