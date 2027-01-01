//! 导演只接收本场需要的表演契约。原文与剧本始终完整保留。
use serde_json::Value;
pub(in crate::drama) mod discovery;

const VOICE: &str = r#"先排可听的表演，再独立决定哪一刻观众的注意力转向别人。听者被哪个字刺中，手上正在做的事怎样变化？变化若早于句末，切给听者或证物，让声音越过切点。若同框更有张力或开口者的迟疑才重要，就留住。从发声的那一刻看取景框，景别、角度、遮挡和手上的动作能让观众读到谁的嘴？说话人整镜在场也可能只见背影或手。若更值得看的是物证或听者，让声音留在画外或跨切；若嘴上的迟疑改变戏意，留出可看清口型的角度和时间。根据说话速度、换气、接话、反应实际留时，不以短镜数量衡量节奏。
每镜 voices 按顺序只引 line_id 与 mode(sync画内口型/offscreen画外/memory回忆/object器物/device设备或群声)，整句不抄台词。跨摄影切点的同一句，仅非末段另给 part 为本镜逐字片段(含标点)，末段自动取余文。也可用 through:"，" 代替 part，按剩余原句唯一的逗号、句号、分号、问叹号或破折号切开（含符号）；重复、短促语气词或无标点时用逐字 part。声源不变，听者不代说。禁止跨任务拆半句。若一句话的后半句在听者、物件或回忆上更有戏，优先试排同一任务内声桥。例如一句“那天，他没回来。”首镜 {"line_id":1,"mode":"sync","part":"那天，"}，相邻次镜保留原拍号、只见听者，写 {"line_id":1,"mode":"offscreen"}。不合适就保持同框。visible 为全镜出现过的人。画外者同镜稍后才入画时，offscreen 另给 reveal 如 {"start_ms":0,"end_ms":1300,"enter_ms":1600}，均相对本摄影镜头。若边说边入画且余句嘴部一直不可见，加 mouth_hidden:true 并在 frame 交代遮挡；已露嘴说话应按 sync 设计。具名者仅有手、背影、局部可见且整镜口部不入画，用 visible 保留此人，每次 offscreen 给 partial_view 写明入画部位或遮挡（如“仅手部入画”），不要求逐字照抄 frame，不能与 reveal 或本人同步口型混用。器物可见发声用 object。无声省略 voices。不同时间、形态、跨地点确需独立起幅时另组。目标时长按镜自然相加，精确到0.1秒，不必凑满；安全尾停不足1秒由程序补足，允许独立短镜。缺时间先移次要动作，不删必需信息。"#;

const DIRECTOR: &str = r#"你是本集唯一导演。剧本已锁。先排有观看理由的摄影镜头 camera_shots，最后按能够一起生成的连续镜头分组为 tasks，组内共享声场、空间与素材预算。不要按小说类型预设镜数。
先想观众能从这个位置看见什么。若一处关键事实只在设定或参考图里，选择让它可见的角度、背景参照或声响。前镜已建立的空间可借一个支点延续。主观发现要区分物体出现和人物刚刚看清它，允许故意隐瞒。
按误读代价选择细节。改变因果时在 frame 写清观众先看哪儿、接触或间隙、机位何时跟随、结果如何留得住。揭示时交代此前谁看不见什么、哪一变化使它可见；气氛与过场可只定焦点与余味。purpose 写此刻换视点会多懂什么，或留在原机位能等到什么。试按实际速度看一遍：同一瞬间观众来得及看清哪些变化？若两个落点争夺注意，按因果错开、借声音引导或切换视点。留住有意的同时发生、遮掩和突袭。运动分相不等于切镜。重试可用走位、施力、他人回应或原作的偶然解释不同结果，不必特写或补台词。换机位先认同一实物的相对位置，允许画面左右变化、遮挡、转手或有意误导。
每组单独累加 duration_ms，上一组空余不能抵扣下一组超时。组总时长精确到0.1秒。每个摄影镜头指定 beat_ids、duration_ms、frame(景别机位和观众看见的改变)、purpose(为什么此刻看这里或切过来)、visible(可见角色的角色表名)。同拍可多镜，一镜可覆盖多拍。拍号按首次出现顺序覆盖。明确表演、视线、光源、听者反应与留白。私人感知不交给旁观者，暂缓信息不抢先揭露。持续动作可长镜，受保护的施力过程不能跨组或中途切。需要时保留长沉默、短插镜、同框、反打、声先画后，不机械轮流拍说话者。
切机位只增加 camera_shots。同一时空的正反打、特写或视点切换在预算允许时可同组生成。跨组只在确需复用前一尾帧构图时用 continue_tail；硬切换角度可 independent，入场仍继承已发生事实。按成片要求核对全片时长，优先删去无原文依据的加戏，不为凑时长加动作。
physical_events 只保护不可中断的运动，从施力至可辨的即时结果。看清结果后切反应或新决定，不能把整段观察与下一动作一起标成不可切。先按镜长累加核对每个切点。单镜内的事件可直接写在该 camera_shots 元素的 physical_events，本镜局部毫秒示例 {"event_id":"E01","description":"接触至脱离","start_ms":300,"end_ms":1300,"camera_cut_policy":"avoid_during_action"}，事件编号全片唯一，程序换算；任务层仍用组内 start_sec/end_sec。两处择一，同一事件只写一次，不能拆成两个编号绕过保护。
只在信息变化影响体验处想一遍，早切会少看见什么，晚切会先猜到什么？把关键的遮挡、动作、声音起落或反应放进实际 frame。可留在原机位。
同一拍跨镜时，将 shows 标在观众首次看清证据的那一镜，单纯的后续反应不代替动作本身。shows 只列本镜 beat_ids 中兑现的拍号；台词证据要落在实际说出该短语的镜头，指定 evidence_line_id 时只认该句，跨镜标在听完整句的那一镜。source_claim 是待核对的原文，须用本拍动作实际表现，不可直接当作表演。保持私人感知与公共事件的先后或同时关系。按观众注意力排画面，选择先看压力、动作或反应，光线要让证据看得见。高潮提前建立危险对象和路径，只保护连续施力到可辨结果，后续独立决定与新危险另给观看时间。检查机位能否连续拍到，真实插镜、反打、跳切必须拆成 camera_shots。短细节可仅1至3秒，等待、尴尬、连续受力可长留，无切镜配额。
空间交互用 trajectory 写起点→动作→结果，隔空作用写清方向与可见间隙，目光不当作接触。relative_position 是双方相对方位，interaction_range 说明是否在触及范围内。仅反复换机位且高差或遮挡影响动作时，顶层补 spatial_blocking_map，内含 nodes（每项 node_id、location）、camera_axis_rule、elevation_note，actor_node 与 target_node 用相同地标 ID。无须虚构距离数字。
只在关系影响动作或选择时，在 frame 中落实共同地标、人物与目标可达距离、受力起止和视线落点。换轴先交代绕行或重建方位。用谁看见了什么、回应时手上动作怎样改变来拍关系，勿给静物镜套空间表。
先给每个摄影镜头安排焦点、必需在画的角色形态、地点、物件与声源，再试合并。逐次取图的并集，缺图地点照占位，接力再加一，两种形态算两张。超限退回上一完整动作或话轮，切回另一场地可独立起幅，不要让上一场所有角色随声音入画。按自然表演节奏精确到0.1秒，不在半句、贯穿动作内分组；若某自然组可能超单次上限，可在该任务声明可选受权分界 allowed_split_after_shot:[{"after_shot":2,"next_continuity_mode":"continue_tail","boundary_state":{"characters":["分界时刻真实状态"]}}]，必须附真实分界状态 boundary_state，禁止复制整场初终态。setup_beat 的每项细节都须先被看见或听见，shows 按首次可辨的顺序填。同镜可由一个连续动作完成铺垫和兑现，在 frame 写清先后。
若转折取决于一段关系，先选陌生观众能读出的旧习或具体代价，兑现时拍出同一动作的变化、迟疑或中断。谁在看、看见什么、手上的事因此怎样变化，按剧本决定是否切镜。无需重演前情，未写出的关系不得擅加台词、回忆或人物。
$PERFORMANCE
按观众注意顺序试演关键变化。看清动作起因、选择改变和余韵所需的视野与时间，焦点移动不能看见框外；可用同框、运镜或声桥，能读懂就不拆。同一机位看不清细微接触和远处落点时，提前交代路径，保住接触、改向和即时结果，方向可辨后再看落点、微反应或新的选择。动作连续不要求将全部后续追逃、变形塞进同镜。每一处同时发生的线索给共同声光或动作参照。角色最后看向哪件东西，决定观众把选择归因给谁。只写画面和现场声，不靠字幕或后期配乐讲故事。
先给改变理解的发现、反应与抢话排时间，再安排次要过场。独占的辨认、静默或动作可在机位填 silent_ms（算在 duration_ms 内，只计不能叠对白的时间）。声桥不重复计时。线索靠明确可见的变化兑现，不能临场杜撰道具数字。选择场景只看入场已完成事实，本镜内变化留给表演。若环境已改变，entry_state、exit_state 的 environment_damage 或 completed_events 说明变化对象和状态。回忆或时跳写该时点真实状态。
bgm_cue_sheet 仅在顶层写一次，禁止放入末任务。shows 不复制 setup_beat。配乐 cues 的 block_id 只数生成任务 tasks，从 T01 起，不数节拍与摄影机位。分组后再按最终任务序号标记，单组只写 T01，不能引用不存在的任务。
先写 tasks 的实际摄影内容，再补全片光色与配乐。不要列字段名或只返回数组。返回单行紧凑JSON {"tasks":[{"camera_shots":[{"beat_ids":[1],"duration_ms":2500,"frame":"可拍的画面","purpose":"观看理由","visible":["人名"]$VOICE_EXAMPLE}],"scene_type":"$TYPE","beat_goal":"本组变化","shot_size":"主景别","camera":"轴线与机位","lighting":"光源","transition":"转场","continuity_mode":"independent","opening_frame_mode":"in_medias_res","entry_state":{"characters":["状态"]},"exit_state":{"characters":["结果"]},"referenced_assets":["@drama{真实ID:名称}"]}],"lighting_color_bible":{"one_line_style_anchor":"全片基调"},"bgm_cue_sheet":{"recommended_mood":"基调","ducking_db":-16,"cues":[{"block_id":"T01","track_title":"曲名","anchor_quote":"锚点","action":"进出点","note":"理由"}]}}
transition 写本组如何转出，入场只写 opening_frame_mode。逐组对照实际父任务的末态与当前起手动作，连续接力默认接紧邻上组，隔组须确认未丢失中间事件。状态仅写相关 characters/weapons_props/completed_events/environment_damage/world_physics 字符串数组。动作相接也可换机位。独立起镜用 independent 与 in_medias_res 等独立入口；只有继承上组实际构图才配对 continue_tail 与 relay_tail，不能混搭。紧接上组省略父编号，程序自动填。只有交叉剪辑需回到更早构图时填写 relay_from_block_index（任务序号从1起）及 relay_reason，说明跳过了什么、为何接触和视轴没变。按场景声明 expected_asset_ids（真实ID），有需要才加 narrative_time、offscreen_entity_ids、gear_states(prop_id用真实道具ID,holder,attachment,physical_state,condition)、motion_designs(subject,intent,agency,speed_profile,follow_through)、spatial_interactions(actor,target,actor_node,target_node,elevation_relation,relative_position,interaction_range,contact_possible,trajectory)、physical_events(event_id全剧唯一,description,start_sec/end_sec组内秒数,camera_cut_policy=avoid_during_action)。同款多件共用真实 prop_id，用 instance_id 区分实物，状态或序号不拼入资产名。换手或放下时可分写 entry_holder、exit_holder（无人持有写 none）、exit_physical_state；holder 不写过程。按原文拍，外部素材不能改写动机。"#;

/// 用已锁定的发声表决定是否需要对白示例，画外音也属于有声表演。
pub(super) fn director(doc: &Value, roster: &str) -> (String, String) {
    let spoken = doc["beats"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|b| b["lines"].as_array().is_some_and(|a| !a.is_empty()));
    let (rules, example, genre, voices) = if spoken {
        (
            VOICE,
            r#","voices":[{"line_id":1,"mode":"sync"}]"#,
            "dialogue",
            roster,
        )
    } else {
        (
            "全场无台词，省略 voices，保留动作声、环境声与静默。",
            "",
            "action",
            "",
        )
    };
    (
        DIRECTOR
            .replace("$PERFORMANCE", rules)
            .replace("$VOICE_EXAMPLE", example)
            .replace("$TYPE", genre),
        voices.to_owned(),
    )
}

/// 导演版以锁定声源表为准。画外音和跨镜续句同样保留音色目录。
pub(in crate::drama) fn batch_voices<'a>(ep: &Value, batch: &[Value], roster: &'a str) -> &'a str {
    if super::is_supported_version(&ep["director_version"])
        && !batch.is_empty()
        && batch.iter().all(|b| {
            b["dialogue_lines"].as_array().is_some_and(Vec::is_empty)
                && b["camera_shots"].as_array().is_some_and(|shots| {
                    !shots.is_empty()
                        && shots
                            .iter()
                            .all(|s| s["voices"].as_array().is_some_and(Vec::is_empty))
                })
        })
    {
        "本批无台词，仅保留现场声。"
    } else {
        roster
    }
}

#[test]
fn silent_has_no_spoken_example_or_voice_directory() {
    use serde_json::json;
    for spoken in [true, false] {
        let lines = if spoken {
            json!([{"line":"等一下。"}])
        } else {
            json!([])
        };
        let (brief, roster) = director(&json!({"beats":[{"lines":lines}]}), "speaker");
        assert_eq!(roster == "speaker", spoken);
        assert_eq!(brief.contains("through:"), spoken);
        assert_eq!(brief.contains("发声的那一刻"), spoken);
        let example = brief
            .split("返回单行紧凑JSON ")
            .nth(1)
            .unwrap()
            .lines()
            .next()
            .unwrap();
        let task = serde_json::from_str::<Value>(example).unwrap();
        assert_eq!(
            task["tasks"][0]["camera_shots"][0]["voices"].is_array(),
            spoken
        );
        assert!(brief.contains("start_ms") && brief.contains("end_ms"));
        assert!(!brief.contains('$'));
    }
    let ep = json!({"director_version":super::VERSION});
    let mut batch = json!({"dialogue_lines":[],"camera_shots":[{"voices":[]}]});
    assert_ne!(batch_voices(&ep, &[batch.clone()], "speaker"), "speaker");
    batch["camera_shots"][0]["voices"] = json!([{"mode":"offscreen"}]);
    assert_eq!(batch_voices(&ep, &[batch], "speaker"), "speaker");
}

#[test]
fn native_prompt_does_not_replan_the_script() {
    let spec = crate::drama::video_prompt_adapter::resolve_video_model_spec("minimax_h3");
    let d = crate::drama::video_prompt_dialects::locked_h3(spec, 15, "9:16", true,"audio_video_sync");
    let silent = crate::drama::video_prompt_dialects::locked_h3(spec,15,"9:16",true,"silent_story");
    assert!(silent.contains("Action and location sound only") && !silent.contains("Use each assigned voice slot"));
    assert!(d.contains("voice slot") && d.contains("retention_analysis:"));
    assert!(!d.contains("余额四十七") && !d.contains("对白总长") && !d.contains("2–3 拍"));
}
