//! 自动后期回归。输入为本机素材或合成探测值，不提交生成请求。
use super::*;
use super::{bridge::Host, session::Session, timeline::Probes};
use std::collections::HashMap;

pub(super) fn example() -> Plan {
    let ep = json!({"episodes":[{"episode_num":2,"video_15s_blocks":[
        {"duration_sec":12,"dialogue_lines":[{"line":"开门。"}]},
        {"duration_sec":2,"continuity_mode":"continue_tail"}]}]});
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    std::fs::create_dir_all(root.join("sfx_library")).unwrap();
    let plan = prepare(
        &root, &root,
        &ep,
        &AiCanvasExportOptions { post_mode: Mode::Effects, post_episode: 2, ..Default::default() },
    )
    .unwrap()
    .unwrap()
    .plan;
    std::fs::remove_dir_all(root).unwrap();
    plan
}

struct Fake {
    editor: Value,
    ctx: Value,
    n: usize,
    writes: usize,
    submits: usize,
    opened: bool,
    lost: bool,
    probes: Probes,
    frames: HashMap<String, Vec<u8>>,
    seconds: f64,
}

impl Fake {
    fn new(p: &Plan) -> Self {
        let anchor = &p.shots[0].id;
        Self {
            editor: json!({"editorId":format!("canvas::{anchor}"),"name":p.name(),"anchorNodeId":anchor,
            "version":"first","tracks":p.empty(),"output":p.output()}),
            ctx: json!({"kind":"canvas","projectId":"project","episodeId":"ep2","canvasId":"canvas","runtimeEpoch":"test"}),
            n: 0,
            writes: 0,
            submits: 0,
            opened: false,
            lost: false,
            probes: Probes::new(),
            frames: HashMap::new(),
            seconds: p.summary.seconds,
        }
    }
}

impl Host for Fake {
    fn call(&mut self, tool: &str, args: Value, ctx: Option<&Value>) -> AppResult<(Value, Value)> {
        let out = match tool {
            "window_list" => json!({"windows":[{"label":if self.opened{"video-editor"}else{"main"}}]}),
            "video_editor_list" => json!({"editors":[self.editor]}),
            "video_editor_get" => self.editor.clone(),
            "canvas_query" => {
                json!({"nodes":args["nodeIds"].as_array().unwrap().iter().enumerate().map(|(i,id)|
                if id.as_str().unwrap().starts_with("nw-ep"){
                    json!({"type":"source-audio","id":id,"status":"success","outputKind":"audio","nodeHash":"stable"})
                }else{
                    json!({"type":"ai-video","id":id,"status":if i<self.n{"success"}else{"running"},
                        "outputKind":"video","nodeHash":"stable"})
                }).collect::<Vec<_>>()})
            }
            "video_media_extract_frames" => {
                let id = args["nodeId"].as_str().unwrap();
                let frames = &self.frames[id];
                let samples = args["timestamps"].as_array().unwrap();
                assert!(samples.len() <= 6);
                let gray = samples
                    .iter()
                    .map(|t| {
                        let a = (t.as_f64().unwrap() * 24.).round() as usize * 2560;
                        &frames[a..a + 2560]
                    })
                    .collect::<Vec<_>>();
                json!({"nodeId":id,"gray":gray})
            }
            "video_media_probe" if self.probes.contains_key(args["nodeId"].as_str().unwrap()) => {
                self.probes[args["nodeId"].as_str().unwrap()].clone()
            }
            "video_media_probe" => {
                json!({"nodeId":args["nodeId"],"decodable":true,"width":768,"height":1344,"audioCodec":"aac",
                "duration":match args["nodeId"].as_str().unwrap(){"result"=>self.seconds,id if id.ends_with("01")=>12.25,_=>2.1}})
            }
            "video_editor_update" => {
                self.writes += 1;
                assert_eq!(ctx, Some(&self.ctx));
                assert_eq!(args["expectedVersion"], self.editor["version"]);
                self.editor["version"] = json!("new");
                self.editor["tracks"] = args["tracks"].clone();
                self.editor["output"] = args["output"].clone();
                self.editor["duration"] = json!(self.seconds);
                if self.lost {
                    return Err(AppError::io("lost"));
                }
                self.editor.clone()
            }
            "video_editor_export" => {
                self.submits += 1;
                assert_eq!(args["expectedVersion"], "new");
                json!({"jobId":"job","editorId":self.editor["editorId"],"version":"new"})
            }
            "video_editor_export_status" => json!({"jobId":"job","editorId":self.editor["editorId"],
                "version":"new","status":"succeeded","nodeId":"result"}),
            _ => panic!("unexpected tool {tool}"),
        };
        Ok((out, self.ctx.clone()))
    }
}

#[test]
fn waits_then_writes_once_preserving_short_beats_and_speech() {
    let p = example();
    let mut f = Fake::new(&p);
    let mut session = Session::default();
    f.n = 1;
    assert!(!session.step(&mut f, &p, || false).unwrap().0);
    f.opened = true;
    f.n = 2;
    assert!(!session.step(&mut f, &p, || false).unwrap().0);
    assert_eq!(f.writes, 0);
    f.opened = false;
    assert!(!session.step(&mut f, &p, || false).unwrap().0);
    assert!(session.step(&mut f, &p, || false).unwrap().0);
    assert_eq!((f.writes, f.submits), (1, 1));
    assert_eq!(f.editor["tracks"][0]["clips"][0]["sourceIn"], 0.);
    assert_eq!(f.editor["tracks"][0]["clips"][1]["timelineStart"], 12.);
}

#[test]
fn edit_switch_cancel_and_lost_ack_never_overwrite() {
    for case in 0..4 {
        let p = example();
        let mut f = Fake::new(&p);
        let mut session = Session::default();
        session.step(&mut f, &p, || false).unwrap();
        f.n = 2;
        match case {
            0 => f.editor["version"] = json!("manual"),
            1 => f.ctx["projectId"] = json!("switched"),
            2 => f.lost = true,
            _ => {}
        }
        assert!(session.step(&mut f, &p, || case == 3).is_err());
        assert_eq!(f.writes, usize::from(case == 2));
        assert_eq!(f.submits, 0);
    }
}

#[test]
fn disabled_and_missing_media_fail_closed() {
    assert!(prepare(Path::new("."), Path::new("."), &Value::Null, &Default::default()).unwrap().is_none());
    assert!(example().assemble(&Probes::new()).is_err());
    assert!(bridge::Client::parse(b"{}").is_err());
}

#[test]
#[ignore = "需要显式指定隔离工作区及已有成片"]
fn local_fixture_export_and_real_media_plan() {
    let root = std::path::PathBuf::from(std::env::var_os("NW_POST_FIXTURE").unwrap());
    assert!(root.join(".isolated").is_file());
    let opts = AiCanvasExportOptions { native_project: true, post_mode: Mode::Score, ..Default::default() };
    let receipt =
        crate::files::project_archive::export_ai_canvas_bundle(&root, "post_test", Some(opts.clone())).unwrap();
    let plan = watch::published_plan(&receipt.archive_sha256);
    let mut fake = Fake::new(&plan);
    let catalog: Probes = serde_json::from_slice(&std::fs::read(root.join("probes.json")).unwrap()).unwrap();
    for id in plan.ids() {
        let mut probe = catalog
            .get(&id)
            .or_else(|| {
                catalog.iter().find(|(k, _)| k.starts_with(id.rsplit('-').next().unwrap())).map(|t| t.1)
            })
            .unwrap()
            .clone();
        probe["nodeId"] = json!(id);
        fake.probes.insert(id, probe);
    }
    let paths: Value = serde_json::from_slice(&std::fs::read(root.join("paths.json")).unwrap()).unwrap();
    for i in 0..plan.shots.len() {
        let shot = &plan.shots[i];

        let frames = std::process::Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-i",
                paths[&shot.id].as_str().unwrap(),
                "-an",
                "-vf",
                "fps=24,scale=40:64:flags=bilinear,format=gray",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(frames.status.success());
        fake.frames.insert(shot.id.clone(), frames.stdout);
    }
    let mut session = Session::default();
    for count in 0..=plan.shots.len() {
        fake.n = count;
        assert!(!session.step(&mut fake, &plan, || false).unwrap().0);
        assert_eq!(fake.writes, usize::from(count == plan.shots.len()));
    }
    assert!(session.step(&mut fake, &plan, || false).unwrap().0);
    assert_eq!((fake.writes, fake.submits), (1, 1));
    let edit = json!({"tracks":fake.editor["tracks"],"output":fake.editor["output"]});
    let probes = &fake.probes;
    for clip in edit["tracks"].as_array().unwrap().iter().flat_map(|t| t["clips"].as_array().unwrap()) {
        let end = clip["sourceOut"].as_f64().unwrap();
        assert!(end <= probes[clip["nodeId"].as_str().unwrap()]["duration"].as_f64().unwrap());
        if let Some(points) = clip["volumePoints"].as_array() {
            assert!(points.len() <= 40 && points.windows(2).all(|a| a[0]["t"].as_f64() < a[1]["t"].as_f64()));
            assert!(points.last().unwrap()["t"].as_f64().unwrap() < end);
        }
    }
    std::fs::write(
        root.join("result.json"),
        serde_json::to_vec_pretty(&json!({"edit":edit,"receipt":receipt})).unwrap(),
    )
    .unwrap();
}

#[test]
fn routes_unrelated_scenes_and_respects_silence() {
    let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    let dir = root.join("sfx_library");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("door.wav"), b"fixture").unwrap();
    std::fs::write(
        dir.join("manifest.json"),
        json!({"items":[
        {"name":"叩门","file":"door.wav","triggers":["敲门","敲木门"]}]})
        .to_string(),
    )
    .unwrap();
    std::fs::create_dir_all(root.join("bgm_library")).unwrap();
    std::fs::write(root.join("bgm_library/piano_bed.wav"), b"fixture").unwrap();
    let ep = json!({"episodes":[{"bgm_cue_sheet":{"recommended_mood":"不使用配乐"},
        "video_15s_blocks":[{"duration_sec":8,"camera_shots":[
            {"frame":"没有敲门。","start_ms":0,"duration_ms":3000},
            {"frame":"1.5秒敲木门，不再推近。","start_ms":3000,"duration_ms":5000}]}]}]});
    let p = prepare(&root, &root, &ep, &AiCanvasExportOptions { post_mode: Mode::Director, ..Default::default() })
        .unwrap()
        .unwrap();
    assert!(p.plan.music.is_none());
    assert_eq!(p.plan.cues.len(), 1);
    assert_eq!(p.plan.cues[0].at, 4.5);
    assert!(timing::delta(&[0; 2], &[250; 2]) == 0.);
    let mut aligned = p.plan;
    timing::align(&mut aligned, 0, &[(4.4, 0.), (4.8, 6.)]);
    assert_eq!(aligned.cues[0].at, 4.8);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn loopback_is_scoped_and_cannot_invoke_generation() {
    use std::io::{BufRead, BufReader, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let cfg = json!({"mcpServers":{"ai-canvas":{"args":["--port",server.local_addr().unwrap().port().to_string()],
        "env":{"AI_CANVAS_MCP_TOKEN":"0".repeat(64)}}}});
    let mut client = bridge::Client::parse(cfg.to_string().as_bytes()).unwrap();
    assert!(client.call("canvas_run_nodes", json!({}), None).is_err());
    assert!(client.call("video_editor_update", json!({}), None).is_err());
    let worker = std::thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        let req: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(req["method"], "tools/call");
        assert_eq!(req["params"]["name"], "tools_call");
        assert_eq!(req["params"]["arguments"]["name"], "window_list");
        let result = json!({"version":1,"id":req["id"],"ok":true,"result":{"content":[
            {"type":"text","text":json!({"windows":[]}).to_string()},
            {"type":"text","text":json!({"expectedContext":{"kind":"canvas"}}).to_string()}]}});
        writeln!(stream, "{result}").unwrap();
    });
    let (reply, ctx) = client.call("window_list", json!({}), None).unwrap();
    assert_eq!(reply["windows"], json!([]));
    assert_eq!(ctx["kind"], "canvas");
    worker.join().unwrap();
}

/// 本地虚拟素材仅带元数据。覆盖等待、手改保护、回填及禁止自动合成。
pub(in crate::files) fn exercise_film(prepared: &Prepared) -> Value {
    let plan = &prepared.plan;
    let mut h = Fake::new(plan);
    let mut session = Session::default();
    let output = plan.output();
    for s in &plan.shots {
        h.probes.insert(s.id.clone(), json!({"nodeId":s.id,"duration":s.requested,
            "width":output["width"],"height":output["height"],"audioCodec":"aac","decodable":true}));
    }
    assert!(!session.step(&mut h,plan,||false).unwrap().0);
    assert_eq!(h.writes,0);
    // 不允许在版本令牌相同但内容已经改变的情况下接手时间线。
    h.editor["tracks"][0]["hidden"]=json!(true);
    assert!(session.step(&mut h,plan,||false).is_err());
    assert_eq!(h.writes,0);
    h.editor["tracks"]=plan.empty();
    h.n=plan.shots.len();
    let mut fresh=Session::default();
    assert!(fresh.step(&mut h,plan,||false).unwrap().0);
    assert_eq!((h.writes,h.submits),(1,0));
    let clips=h.editor["tracks"][0]["clips"].as_array().unwrap();
    let mut cursor=0.0f64;
    for c in clips {
        let at=c["timelineStart"].as_f64().unwrap();
        assert!((at-cursor).abs()<0.0001);
        cursor+=c["sourceOut"].as_f64().unwrap()-c["sourceIn"].as_f64().unwrap();
    }
    assert!((cursor-plan.summary.seconds).abs()<=0.5/24.+1e-8);
    h.editor
}

/// 模拟已有本地配乐和拟音的探测数据，不合成或打开任何媒体。
pub(in crate::files) fn film_with_sound(prepared: &Prepared) -> Value {
    let mut p = prepared.plan.clone();
    let mut probes = Probes::new();
    for s in &p.shots {
        probes.insert(s.id.clone(), json!({"duration":s.requested,"decodable":true,
            "width":768,"height":1344,"audioCodec":"aac"}));
    }
    p.music = Some(("score".into(), "配乐".into()));
    p.cues.push(Cue {
        id: "tick".into(), name: "钟表".into(), at: 1.5, length: 0.5, ambience: false,
        detail: false, offset: 0.1, after_action: false, tail: None,
    });
    probes.insert("score".into(), json!({"duration":7,"audioCodec":"aac"}));
    probes.insert("tick".into(), json!({"duration":1,"audioCodec":"aac"}));
    p.assemble(&probes).unwrap()
}
