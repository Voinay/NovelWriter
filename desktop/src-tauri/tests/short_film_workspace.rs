//! 跨模块交叉验收。仅使用临时项目与本地明文回包，不需要 API 配置，不写正式作品。
use novelwriter_studio_lib::drama::short_film as film;
use novelwriter_studio_lib::novel::detail::{get_project_detail, list_projects};
use serde_json::{json, Value};
use std::fs;

/// 正式创意、投票和补问服务经过同一个回环端点。拒绝尝试连接任何其他模型。
#[tokio::test]
async fn isolated_creation_then_blind_review_does_not_select_a_winner() {
    use novelwriter_studio_lib::security::config::resolve_slot_chain;
    use std::io::{BufRead, BufReader, Read, Write};
    let root = tempfile::tempdir().unwrap();
    let ws = root.path();
    fs::create_dir_all(ws.join("projects")).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    let config = json!({"modelRegistry":{
        "providers":[{"id":"local","baseUrl":base,"apiKey":"test-only","protocol":"openai_chat"}],
        "models":[{"id":"fake","providerId":"local","modelId":"local-film-fixture"}],
        "bindings":{"reasoning":{"primaryModelId":"fake"}}
    }});
    fs::write(ws.join("desktop_settings.json"), config.to_string()).unwrap();
    let route = resolve_slot_chain(ws, "reasoning").unwrap();
    assert_eq!(route.len(), 1);
    assert_eq!(route[0].base_url, base);
    assert_eq!(route[0].model, "local-film-fixture");
    let slug = "film_mock";
    let request = "  来自委托的原句。";
    film::store_init::init_short_film_project(ws,serde_json::from_value(json!({
        "slug":slug, "storyType":"unit_story", "ipId":null, "rawRequest":request,
        "authScope":"open", "deliveryGoal":"short", "targetDurationSec":0,
        "selectedMemberIds":[], "selectedSceneIds":[], "selectedProductIds":[], "selectedPropIds":[],
        "roleNames":{}, "enabledSkillIds":[], "contentLanguage":"zh-CN", "visualStyleMode":"primary",
        "styleSwitchTrigger":""
    })).unwrap()).unwrap();
    let server = std::thread::spawn(move || {
        let mut received = Vec::new();
        for answer in [
            "【方案一】\n创意｜方向原件一\n梗概｜原稿甲文。\n【方案二】\n创意｜方向原件二\n梗概｜原稿乙文。".to_string(),
            json!({"verdict":"pick","topPick":"甲","excluded":["甲"],"keyReason":"矛盾票"}).to_string(),
            json!({"verdict":"pick","topPick":"甲","keyReason":"已澄清"}).to_string(),
        ] {
            let (mut socket, _) = listener.accept().unwrap();
            socket.set_read_timeout(Some(std::time::Duration::from_secs(5))).unwrap();
            let mut reader = BufReader::new(&socket);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).unwrap() > 0);
            }
            assert!(headers.starts_with("POST /v1/chat/completions "));
            let length: usize = headers.to_lowercase().lines()
                .find_map(|line| line.strip_prefix("content-length: ")?.parse().ok()).unwrap();
            let mut buf = vec![0;length];
            reader.read_exact(&mut buf).unwrap();
            let payload: Value = serde_json::from_slice(&buf).unwrap();
            assert_eq!(payload["model"], "local-film-fixture");
            received.push(payload["messages"][1]["content"].as_str().unwrap().to_owned());
            let event = json!({"choices":[{"index":0,"delta":{"content":answer},"finish_reason":"stop"}]});
            let body = format!("data: {event}\n\ndata: [DONE]\n\n");
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
        received
    });
    let created = film::service::generate_short_film_pitches(
        None,
        ws,
        serde_json::from_value(json!({
            "slug":slug,"expectedCommissionRev":1,"mode":"dual_compare"
        }))
        .unwrap(),
        || Ok(()),
    )
    .await
    .unwrap();
    let batch = created.active_batch.unwrap();
    assert_eq!(batch.candidates.len(), 2);
    let result = film::service::recommend_short_film_pitches(
        None,
        ws,
        serde_json::from_value(json!({
            "slug":slug,"batchId":batch.batch_id,"mode":"standard_single"
        }))
        .unwrap(),
        || Ok(()),
    )
    .await
    .unwrap();
    let received = server.join().unwrap();
    assert!(received[0].contains(request));
    let ballot: Value = serde_json::from_str(&received[1]).unwrap();
    assert_eq!(ballot["匿名候选"].as_object().unwrap().len(), 2);
    assert!(!received[1].contains("cand-") && !received[1].contains("local-film-fixture"));
    assert!(received[2].contains("需要补正"));
    let rec = &result.recommendations[0];
    assert_eq!(rec.top_pick_id.as_ref(), rec.rounds[0].blind_map.get("甲"));
    assert!(result.current_selection.is_none());
    assert!(!ws.join("projects/film_mock/chapters/ch_001.md").exists());
}

#[test]
fn zero_chapter_film_is_reachable_through_real_shelf_and_detail() {
    let root = tempfile::tempdir().unwrap();
    let ws = root.path();
    fs::create_dir_all(ws.join("projects")).unwrap();
    let slug = "film_local";
    let dir = ws.join("projects").join(slug);
    let launch = json!({
        "slug":slug, "storyType":"unit_story", "ipId":null, "rawRequest":"写一段不改结尾的短片。",
        "authScope":"fidelity", "deliveryGoal":"short", "targetDurationSec":0, "durationMode":null,
        "selectedMemberIds":[], "selectedSceneIds":[], "selectedProductIds":[], "selectedPropIds":[],
        "roleNames":{}, "enabledSkillIds":[], "contentLanguage":"zh-CN", "visualStyleMode":"primary",
        "styleSwitchTrigger":""
    });
    let first =
        film::store_init::init_short_film_project(ws, serde_json::from_value(launch).unwrap())
            .unwrap();
    assert!(first.enabled);
    assert!(first.current_selection.is_none());
    assert!(list_projects(ws).unwrap().iter().any(|p| p.slug == slug));
    let text = "被剪断的电影，最后一格还留在放映机上。";
    let view = film::store_mutations::import_source_draft(
        ws,
        serde_json::from_value(json!({
            "slug":slug,"expectedCommissionRev":1,"synopsis":text,"selectImmediately":true
        }))
        .unwrap(),
    )
    .unwrap();
    let selected = view.current_selection.unwrap();
    assert_eq!(selected.synopsis, text);
    let detail = serde_json::to_value(get_project_detail(ws, slug).unwrap()).unwrap();
    assert_eq!(detail["workspace"]["projectMode"], "ip_story");
    assert_eq!(detail["workspace"]["shortFilmEnabled"], true);
    assert_eq!(
        detail["workspace"]["shortFilmSelectedId"],
        selected.selection_id
    );
    assert_eq!(detail["chapterIndex"], json!([]));
    assert_eq!(detail["chapters"], json!([]));
    assert!(detail["storyBible"].is_object());
    for rel in [
        "chapters/ch_001.md",
        "state/brief",
        "state/pitches",
        "drama/drama_pack.json",
    ] {
        assert!(!dir.join(rel).exists(), "unexpected output {rel}");
    }
    // 选定稿和工作稿各自推进，旧选择须可取回，不能被新编辑偷偷替换。
    let updated = film::store_mutations::update_candidate_draft(
        ws,
        serde_json::from_value(json!({
            "slug":slug,"batchId":selected.batch_id,"candidateId":selected.candidate_id,
            "guard":{"expectedBatchId":selected.batch_id,"expectedCandidateRev":1,
                     "expectedContentSha256":selected.content_sha256},
            "synopsis":"  显式修改。\n"
        }))
        .unwrap(),
    )
    .unwrap();
    assert!(updated.selection_outdated);
    assert_eq!(updated.current_selection.unwrap().synopsis, text);
    let base = dir.join("state/short_film");
    let path = base
        .join("pitches/batches")
        .join(format!("{}.json", selected.batch_id));
    let pristine = fs::read(&path).unwrap();
    let mut batch: Value = serde_json::from_slice(&pristine).unwrap();
    batch["candidates"][0]["revisions"][0]["synopsis"] = json!("历史稿被误改");
    fs::write(&path, serde_json::to_vec(&batch).unwrap()).unwrap();
    assert!(film::store::get_short_film_workspace(ws, slug).is_err());
    fs::write(&path, &pristine).unwrap();
    let current = base.join("selections/current.json");
    let mut sel: Value = serde_json::from_slice(&fs::read(&current).unwrap()).unwrap();
    sel["synopsis"] = json!("绕开界面的外部修改");
    fs::write(&current, serde_json::to_vec(&sel).unwrap()).unwrap();
    assert!(film::store::get_short_film_workspace(ws, slug).is_err());
    // 即使在读回工作区时才发现已有文件损坏，也不允许把新版本留在磁盘上。
    assert!(film::store_mutations::import_source_draft(
        ws,
        serde_json::from_value(json!({
            "slug":slug,"expectedCommissionRev":1,"synopsis":"未成功保存","selectImmediately":false
        }))
        .unwrap()
    )
    .is_err());
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
}

/// 可选历史回放只读离线精简包。stories 包含原文及独立分段摘要，votes 包含原始票/顺序/预期，audits 为历史核查。
#[test]
#[ignore = "requires NW_FILM_REPLAY offline evidence outside repository"]
fn historical_text_preserves_identity_and_votes() {
    use film::parser::{parse_legacy_pipe_ballot, parse_pitch_reply, parse_r57_verify_json};
    use film::ShortFilmPitchMode::*;
    let path = std::env::var_os("NW_FILM_REPLAY").unwrap();
    let pack: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    let mut cards = 0;
    let mut ballots = 0;
    let mut checks = 0;
    for item in pack["stories"].as_array().unwrap() {
        let hashes = item["hashes"].as_array().unwrap();
        let mode = match hashes.len() {
            1 if item["fidelity"] == true => FidelityOnly,
            1 => SingleFast,
            2 => DualCompare,
            3 => TripleDeep,
            _ => panic!("unsupported sample"),
        };
        let (rows, warnings) = parse_pitch_reply(item["raw"].as_str().unwrap(), mode);
        assert_eq!(rows.len(), hashes.len(), "{} {warnings:?}", item["id"]);
        for (row, hash) in rows.iter().zip(hashes) {
            assert_eq!(
                film::text_sha256(&row.raw_text),
                hash.as_str().unwrap(),
                "{}",
                item["id"]
            );
            assert!(!row.synopsis.trim().is_empty());
            cards += 1;
        }
    }
    for item in pack["votes"].as_array().unwrap() {
        let map = ["甲", "乙", "丙"]
            .iter()
            .zip(item["order"].as_array().unwrap())
            .map(|(k, v)| (k.to_string(), v.as_str().unwrap().to_owned()))
            .collect();
        let (_, pick, set, _, _) =
            parse_legacy_pipe_ballot(item["text"].as_str().unwrap(), &map).unwrap();
        assert_eq!(json!(pick), item["vote"]);
        assert_eq!(json!(set), item["shortlist"]);
        ballots += 1;
    }
    for item in pack["audits"].as_array().unwrap() {
        let data = parse_r57_verify_json(item["raw"].as_str().unwrap()).unwrap();
        for (idx, key) in ["protectedChoices", "contradictions", "unverifiedItems"]
            .iter()
            .enumerate()
        {
            assert_eq!(data[*key], item["expected"][idx]);
        }
        checks += 1;
    }
    assert!(cards > 0 && ballots > 0 && checks > 0);
    println!("Replayed {cards} candidates, {ballots} ballots, {checks} audits");
}
