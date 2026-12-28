//! P1a 阶段离线回归验收测试（覆盖 1.1 上下文/Skills 角色隔离、1.2 编剧协议加固、1.3 导演 shows/partial_view 兼容、1.4 自然分组/安全补尾/受权拆分）。

use serde_json::json;
use std::fs;

use crate::drama::director_plan::validate_director_plan_completeness;
use crate::drama::screenplay::{projection, review, script, source_scope};
use crate::drama::shotlist_compiler::ScriptCompileConfig;
use crate::novel::presets::{
    build_profile_prompt_directives, build_screenplay_profile_directives, CreationProfile,
};
use crate::novel::skills_routing::{build_role_skills_prompt_block, SkillRole};
use crate::novel::skills_store::set_project_enabled_skills;

#[test]
fn p1a_1_1_profile_projection_context_isolation_and_role_skills() {
    let profile = CreationProfile {
        genre_id: "urban_light_fantasy".into(),
        genre_label: "都市轻奇幻".into(),
        orientation: "ai_visual".into(),
        target_chapter_words: 3000,
        planned_total_chapters: 12,
        ending_mode: "season_stinger".into(),
        ..Default::default()
    };
    let novel_dir = build_profile_prompt_directives(&profile);
    let sp_dir = build_screenplay_profile_directives(&profile);
    // 普通小说指令保持原样（含单章目标字数、120s 奇观、完结规划）
    assert!(novel_dir.contains("单章目标体量") && novel_dir.contains("120s") && novel_dir.contains("完结规划"));
    // 影视改编投影剥离网文字数、120s 配额与完结章数，但保留用户指定的奇观风格倾向
    assert!(!sp_dir.contains("单章目标体量") && !sp_dir.contains("120s") && !sp_dir.contains("完结规划"));
    assert!(sp_dir.contains("奇观导向"));

    // 角色隔离 Skills 路由
    let tmp = std::env::temp_dir().join(format!("nw_p1a_skills_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let proj = tmp.join("projects/demo");
    fs::create_dir_all(&proj).unwrap();
    set_project_enabled_skills(
        &tmp,
        "demo",
        &[
            "dialogue-subtext".into(),
            "cinematic-blocking".into(),
            "fight-scene-director".into(),
            "voice-design-acoustic-7d".into(),
        ],
    )
    .unwrap();
    let (w_txt, w_man) = build_role_skills_prompt_block(&tmp, &proj, SkillRole::Writer, &[]);
    let (d_txt, d_man) = build_role_skills_prompt_block(&tmp, &proj, SkillRole::Director, &[]);
    let (v_txt, v_man) = build_role_skills_prompt_block(&tmp, &proj, SkillRole::VoiceCasting, &[]);
    assert!(w_man.injected_ids.contains(&"dialogue-subtext".to_string()));
    assert!(!w_man.injected_ids.contains(&"voice-design-acoustic-7d".to_string()));
    assert!(!w_man.injected_ids.contains(&"cinematic-blocking".to_string()));
    assert!(!w_man.injected_ids.contains(&"fight-scene-director".to_string()));
    assert!(w_txt.contains("潜台词"));
    assert!(d_man.injected_ids.contains(&"cinematic-blocking".to_string()));
    assert!(d_man.injected_ids.contains(&"fight-scene-director".to_string()));
    assert!(!d_man.injected_ids.contains(&"voice-design-acoustic-7d".to_string()));
    assert!(!d_txt.is_empty());
    assert!(v_man.injected_ids.contains(&"voice-design-acoustic-7d".to_string()));
    assert!(!v_man.injected_ids.contains(&"cinematic-blocking".to_string()));
    assert!(!v_txt.is_empty());

    // 保密字段剥离与分区上下文隔离
    let mut brief = json!({
        "series_title": "孤舟",
        "forbidden_premature_spoilers": ["真正卧底是船长"],
        "next_chapter_spoiler": "下章爆炸"
    });
    source_scope::scope(&mut brief, "甲站在甲板上。");
    let ctx = source_scope::build_isolated_episode_context(
        1, "开篇", "写实", "", "", "前情：昨夜大雨。", "@drama{char-001:甲}", "无BGM", &brief, "甲站在甲板上。",
    );
    assert!(!ctx.contains("真正卧底是船长") && !ctx.contains("下章爆炸"));
    assert!(ctx.contains("【只读上游上下文") && ctx.contains("【本集可演正文"));
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn p1a_1_2_line_length_advisory_quote_locate_evidence_and_no_proxy_quota() {
    // 19 字台词不硬拦且原样保留，控制符仍硬拦
    let line19 = "这把钥匙我留了整整七年，今天你必须收下。"; // 20 chars
    assert!(line19.chars().count() >= 19);
    let mut doc = json!({"beats":[{
        "scene":"内景·旧屋", "source":"他把钥匙放上桌。", "action":"甲推过钥匙", "audience":"交接开始",
        "evidence_source": {"kind": "line", "line_index": 1},
        "lines":[{"speaker":"甲","receiver":"乙","voice_source_type":"named_character","line":line19}]
    }]});
    let out = script(&mut doc, "他把钥匙放上桌。", 18).unwrap();
    assert!(out.contains(line19));
    assert_eq!(doc["beats"][0]["lines"][0]["line"], line19);
    assert!(doc["script_warnings"].as_array().is_some_and(|w| !w.is_empty()));

    let mut bad_ctrl = json!({"beats":[{
        "scene":"内景·旧屋", "source":"他把钥匙放上桌。", "action":"甲推过钥匙", "audience":"交接开始",
        "lines":[{"speaker":"甲","receiver":"乙","voice_source_type":"named_character","line":"坏了<d>注入"}]
    }]});
    assert!(script(&mut bad_ctrl, "他把钥匙放上桌。", 18).unwrap_err().contains("控制符"));

    // 引号与句末换段唯一归一；重复句多义不猜
    let src_para = "“别回头。”\n“我已经看见他了。”";
    assert!(review::locate(src_para, "\"别回头。\"\"我已经看见他了。\"").is_some());
    assert!(review::locate("“别回头。”\n“别回头。”", "\"别回头。\"").is_none());

    // evidence_from="lines"：单句可唯一归一，双句歧义绝不擅选
    let mut one_line = json!({"beats":[{
        "scene":"门廊","source":"敲门。","action":"乙抬头","audience":"有人来","evidence_from":"lines",
        "lines":[{"speaker":"甲","receiver":"乙","voice_source_type":"named_character","line":"开门。"}]
    }]});
    script(&mut one_line, "敲门。", 18).unwrap();
    assert_eq!(one_line["beats"][0]["evidence"], "开门。");
    assert_eq!(one_line["beats"][0]["evidence_normalized_from"], "lines");

    let mut two_lines = json!({"beats":[{
        "scene":"门廊","source":"敲门。","action":"两人争执","audience":"僵持","evidence_from":"lines",
        "lines":[
            {"speaker":"甲","receiver":"乙","voice_source_type":"named_character","line":"开门。"},
            {"speaker":"乙","receiver":"甲","voice_source_type":"named_character","line":"不开。"}
        ]
    }]});
    assert!(script(&mut two_lines, "敲门。", 18).unwrap_err().contains("歧义"));

    // 去除 proxy quota：纯氛围单块 0% must_keep_beats 通过蓝图校验
    let atmo_plan = json!({
        "lighting_color_bible": {"one_line_style_anchor": "阴雨冷光"},
        "block_blueprints": [{
            "block_index": 1, "scene_type": "atmosphere", "shot_size": "远景",
            "beat_goal": "雨落空街", "target_duration_sec": 6.0, "generation_duration_sec": 6,
            "continuity_mode": "independent", "opening_frame_mode": "establishing_empty",
            "entry_state": {"characters": ["空街"]}, "exit_state": {"characters": ["雨势渐大"]}
        }]
    });
    assert!(validate_director_plan_completeness(&atmo_plan, 15, 1).is_ok());
}

#[test]
fn p1a_1_3_shows_objects_and_relaxed_partial_view() {
    let mut doc = json!({"beats":[{
        "scene":"门缝","source":"一只手递进钥匙。","action":"甲从门缝伸手递钥匙","audience":"钥匙到手",
        "evidence_from":"action",
        "lines":[{"speaker":"甲","receiver":"乙","voice_source_type":"named_character","line":"拿好了。"}]
    }]});
    script(&mut doc, "一只手递进钥匙。", 18).unwrap();

    // 合法 shows 结构化对象 + 非逐字 partial_view（手部入画）
    let good_plan = json!({"lighting_color_bible":{"one_line_style_anchor":"暗光"},"tasks":[{
        "scene_type":"dialogue","shot_size":"特写","beat_goal":"门缝递钥匙","continuity_mode":"independent","opening_frame_mode":"in_medias_res",
        "entry_state":{"characters":["门半开"]},"exit_state":{"characters":["钥匙到手"]},
        "camera_shots":[{
            "frame":"特写：一只伸进门缝的右手递出冷铁钥匙","purpose":"传递信物","visible":["甲"],
            "beat_ids":[1],"shows":[{"beat_id":1,"evidence":"甲从门缝伸手递钥匙"}],
            "duration_ms":6000,
            "voices":[{"line_id":1,"mode":"offscreen","partial_view":"仅手部入画"}]
        }]
    }]});
    let (ep, _) = projection::project(&doc, good_plan.clone(), &ScriptCompileConfig::default(), 4, 15).unwrap();
    let s0 = &ep["video_15s_blocks"][0]["camera_shots"][0];
    assert_eq!(s0["shows"], json!([1]));
    assert!(s0["shows_provenance"].as_array().is_some_and(|a| a.len() == 1));

    // shows 对象附带事实矛盾时必须报错，绝不静默吞掉
    let mut bad_shows = good_plan.clone();
    bad_shows["tasks"][0]["camera_shots"][0]["shows"] = json!([{"beat_id":1,"evidence":"丙跳窗逃走砸碎玻璃"}]);
    assert!(projection::project(&doc, bad_shows, &ScriptCompileConfig::default(), 4, 15).unwrap_err().contains("矛盾"));

    // partial_view 与口型清晰可见矛盾时拦截
    let mut bad_mouth = good_plan;
    bad_mouth["tasks"][0]["camera_shots"][0]["frame"] = json!("近景：甲正脸开口嘴唇张合递钥匙");
    assert!(projection::project(&doc, bad_mouth, &ScriptCompileConfig::default(), 4, 15).is_err());
}

#[test]
fn p1a_1_4_safe_tail_hold_independent_short_clip_and_authorized_split() {
    let mut doc = json!({"beats":[
        {"scene":"签字室","source":"签下名字。","action":"甲落笔签字","audience":"签完","evidence_from":"action",
         "lines":[{"speaker":"甲","receiver":"乙","voice_source_type":"named_character","line":"签好了。"}]},
        {"scene":"签字室","source":"合上文件夹。","action":"乙合上文件夹离开","audience":"结束","evidence_from":"action"}
    ]});
    script(&mut doc, "签下名字。合上文件夹。", 18).unwrap();

    // 1. 9.8s 早期物理事件 (0.2–2.0s) 允许安全补尾至 10.0s，原切点与 silent_ms 保持不动
    let early_event_plan = json!({"lighting_color_bible":{"one_line_style_anchor":"冷白光"},"tasks":[
        {"scene_type":"dialogue","shot_size":"中景","beat_goal":"签字","continuity_mode":"independent","opening_frame_mode":"in_medias_res",
         "entry_state":{"characters":["甲握笔"]},"exit_state":{"characters":["签完"]},
         "physical_events":[{"event_id":"sign","start_sec":0.2,"end_sec":2.0,"camera_cut_policy":"avoid_during_action"}],
         "camera_shots":[
             {"frame":"甲落笔签字","purpose":"动作","visible":["甲"],"beat_ids":[1],"shows":[1],"duration_ms":5000,"voices":[{"line_id":1,"mode":"sync"}]},
             {"frame":"甲停笔抬眼","purpose":"停顿","visible":["甲"],"beat_ids":[1],"duration_ms":4800,"silent_ms":1200}
         ]},
        // 2. 独立 2.0s 短段（紧接 10s/12s 任务后），绝不强行合并，自动挂 trim_hint
        {"scene_type":"transition","shot_size":"特写","beat_goal":"合卷","continuity_mode":"independent","opening_frame_mode":"in_medias_res",
         "entry_state":{"characters":["文件夹摊开"]},"exit_state":{"characters":["文件夹合上"]},
         "camera_shots":[
             {"frame":"乙合上文件夹","purpose":"收束","visible":["乙"],"beat_ids":[2],"shows":[2],"duration_ms":2000}
         ]}
    ]});
    let (ep, _) = projection::project(&doc, early_event_plan.clone(), &ScriptCompileConfig::default(), 4, 15).unwrap();
    let blks = ep["video_15s_blocks"].as_array().unwrap();
    assert_eq!(blks.len(), 2, "合法独立短段不得强行合并");
    assert_eq!(blks[0]["target_duration_sec"], 10.0);
    assert_eq!(blks[0]["final_hold_ms"], 200);
    assert_eq!(blks[0]["camera_cut_points"], json!([5.0]));
    assert_eq!(blks[0]["camera_shots"][1]["silent_ms"], 1200);
    assert_eq!(blks[1]["target_duration_sec"], 2.0);
    assert_eq!(blks[1]["generation_duration_sec"], 4);
    assert_eq!(blks[1]["trim_hint"]["policy"], "keep_head");

    // 3. 末端危险事件 (8.5–9.8s) 拒绝补尾
    let mut danger_tail = early_event_plan;
    danger_tail["tasks"][0]["physical_events"] = json!([{"event_id":"grab","start_sec":8.5,"end_sec":9.8,"camera_cut_policy":"avoid_during_action"}]);
    assert!(projection::project(&doc, danger_tail, &ScriptCompileConfig::default(), 4, 15).is_err());

    // 4. 超 15s 任务：仅在导演声明安全 allowed_split_after_shot 时拆分，无受权边界时准确报错
    let over_plan_no_auth = json!({"lighting_color_bible":{"one_line_style_anchor":"冷白光"},"tasks":[{
        "scene_type":"dialogue","shot_size":"中景","beat_goal":"全程","continuity_mode":"independent","opening_frame_mode":"in_medias_res",
        "entry_state":{"characters":["甲"]},"exit_state":{"characters":["乙"]},
        "camera_shots":[
            {"frame":"甲落笔签字","purpose":"签字","visible":["甲"],"beat_ids":[1],"shows":[1],"duration_ms":9000,"voices":[{"line_id":1,"mode":"sync"}]},
            {"frame":"乙合上文件夹","purpose":"收束","visible":["乙"],"beat_ids":[2],"shows":[2],"duration_ms":7000}
        ]
    }]});
    assert!(projection::project(&doc, over_plan_no_auth.clone(), &ScriptCompileConfig::default(), 4, 15)
        .unwrap_err()
        .contains("allowed_split_after_shot"));

    let mut over_plan_auth = over_plan_no_auth;
    over_plan_auth["tasks"][0]["allowed_split_after_shot"] = json!([{
        "after_shot": 1,
        "next_continuity_mode": "independent",
        "boundary_state": {"characters": ["甲签字完成", "文件夹尚摊开"]}
    }]);
    let (split_ep, _) = projection::project(&doc, over_plan_auth, &ScriptCompileConfig::default(), 4, 15).unwrap();
    let sblks = split_ep["video_15s_blocks"].as_array().unwrap();
    assert_eq!(sblks.len(), 2);
    assert_eq!(sblks[1]["split_from_authorized_boundary"], true);
    assert_eq!(sblks[0]["exit_state"], sblks[1]["entry_state"]);
    assert_ne!(sblks[0]["exit_state"], sblks[1]["exit_state"]);
}
