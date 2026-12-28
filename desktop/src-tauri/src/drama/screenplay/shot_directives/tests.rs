//! 导演意图回归：对照同义、指向和执行结果，不指定故事或模型。
use super::*;
use crate::drama::screenplay::shot_boundary_check::{
    check_shot_boundaries as check, validate_shot_directives as project,
};
use serde_json::json;

#[test]
fn punctuation_does_not_change_a_directive() {
    for sep in ["，", "。", "；", "\n", ". ", ", "] {
        for (ban, request) in [
            ("这镜别用跳切", "改用匹配剪辑"),
            ("Avoid a jump cut", "Use a match cut instead"),
        ] {
            let frame = format!("{ban}{sep}{request}");
            let p = interpret_shot(&json!({"frame":frame}));
            assert_eq!(
                p.entry_cut,
                EntryCutChoice::Special(CutTechnique::Match),
                "{frame}"
            );
            assert!(p.forbidden_cuts.contains(&CutTechnique::Jump));
            assert!(p.conflicts.is_empty());
        }
    }
}

#[test]
fn destination_survives_entry_verbs_until_retargeted() {
    for frame in [
        "下一镜，用冲击切切入看台。",
        "下个镜头；以跳切入镜。",
        "下一镜。入镜用匹配剪辑。",
        "Next shot, use a jump cut on entry.",
        "下一镜，切入时留半秒黑场。",
    ] {
        let p = interpret_shot(&json!({"frame":frame}));
        assert_eq!(p.entry_cut, EntryCutChoice::Unspecified, "{frame}");
        assert!(p.black_holds.is_empty());
        assert!(!p.deferred_next_shot_notes.is_empty());
    }
    let p = interpret_shot(&json!({"frame":"下一镜用跳切。本镜采用匹配剪辑。"}));
    assert_eq!(p.entry_cut, EntryCutChoice::Special(CutTechnique::Match));
    assert!(p.conflicts.is_empty());
}

#[test]
fn image_properties_are_not_editorial_events() {
    for frame in [
        "演员的外套全黑。",
        "闸机黑屏两秒，乘客仍在画面里。",
        "镜头开头背景全黑，手部有光。",
        "A black screen on the desk reflects the window.",
        "她说“开头留一秒黑场”后离开。",
    ] {
        let shot = json!({"frame":frame,"duration_ms":3000});
        assert!(interpret_shot(&shot).black_holds.is_empty(), "{frame}");
        assert!(check(
            &shot,
            0,
            "The terminal screen goes black for two seconds as the crowd walks past."
        )
        .is_ok());
    }
}

#[test]
fn duration_and_screen_forms_agree_in_both_directions() {
    let required = json!({"frame":"开头留半秒黑场。","duration_ms":1200});
    let ban = json!({"frame":"禁止黑场。","duration_ms":1200});
    for body in [
        "A black screen for half a second. Fade up on the desk.",
        "Black frame for 500 ms. The lamp turns on.",
        "Black for 0.5 seconds. Fade in from black on a lamp.",
        "黑场持续半秒，灯亮。",
    ] {
        assert!(check(&required, 0, body).is_ok(), "{body}");
        assert!(check(&ban, 0, body).is_err(), "{body}");
    }
    assert!(check(&ban, 0, "A black screen for one second. Fade up on a desk.").is_err());
}

#[test]
fn optional_permission_never_reserves_screen_time() {
    let mut shot = json!({"duration_ms":2300,"black_hold":{"position":"opening","duration_ms":1801,"mode":"optional"}});
    assert!(project(&shot, 0, 2300).is_ok());
    assert!(check(&shot, 0, "A flash of gold.").is_ok());
    assert!(check(&shot, 0, "Black for 1801ms. A flash of gold.").is_ok());
    shot["black_hold"]["duration_ms"] = json!(2300);
    assert!(project(&shot, 0, 2300).is_ok());
    assert!(check(&shot, 0, "Black for 2300ms. A flash of gold.").is_err());
    shot["black_hold"]["mode"] = json!("required");
    assert!(project(&shot, 0, 2300).is_err());
}

#[test]
fn local_and_deferred_choices_do_not_cancel_each_other() {
    for frame in [
        "本镜用形状匹配剪辑为下一镜的跳切做铺垫。",
        "下一镜用跳切；此镜用匹配剪辑。",
        "Graphic match cut here. Next shot: jump cut to the bleachers.",
    ] {
        let p = interpret_shot(&json!({"frame":frame}));
        assert_eq!(
            p.entry_cut,
            EntryCutChoice::Special(CutTechnique::Match),
            "{frame}"
        );
        assert!(p.conflicts.is_empty());
        assert!(!p.deferred_next_shot_notes.is_empty());
    }
}

#[test]
fn a_screen_in_the_scene_is_not_a_full_frame_hold() {
    let shot = json!({"duration_ms":1900,"black_hold":false});
    for body in [
        "A handheld receiver displays a black screen for one second. The operator keeps walking.",
        "The glass turns black for a second, reflected hands remain visible.",
        "The camera holds on a black frame around the portrait.",
        "A black cat crosses the desk.",
    ] {
        assert!(check(&shot, 0, body).is_ok(), "{body}");
    }
    for body in [
        "A black screen for one second. Light returns.",
        "The frame goes black for one second. Light returns.",
        "One second of black. Light returns.",
        "A 500-millisecond black screen. Light returns.",
    ] {
        assert!(check(&shot, 0, body).is_err(), "{body}");
    }
}

#[test]
fn actual_holds_must_fit_and_respect_their_position() {
    let s = json!({"duration_ms":1400,"black_hold":[
        {"position":"opening","duration_ms":600},
        {"position":"ending","duration_ms":800,"mode":"optional"}
    ]});
    assert!(project(&s, 0, 1400).is_ok());
    assert!(check(&s, 0, "Black for 600ms. A runner starts.").is_ok());
    assert!(check(
        &s,
        0,
        "Black for 600ms. A runner starts, hold on black for 800ms."
    )
    .is_err());
    let tail = json!({"duration_ms":1400,"black_hold":{"position":"ending","duration_ms":800}});
    assert!(check(&tail, 0, "A runner starts, hold on black for 800ms.").is_ok());
    assert!(check(&tail, 0, "Black for 800ms. A runner starts.").is_err());
}
