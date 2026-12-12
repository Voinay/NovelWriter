//! 合成工作区内验证独占暂存、提交前故障及多份合集的一致性。

use super::text_publication::StagedText;
use super::*;
use std::io::{ErrorKind, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        // 同一进程并行用例可取得相同时间戳，不能共用测试目录。
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let seq = NEXT.fetch_add(1, Ordering::Relaxed);
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("nw-storage-{}-{nonce}-{seq}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn project(&self) -> PathBuf {
        let dir = init_project_dir(&self.0, "book").unwrap();
        fs::write(dir.join("chapters/ch_001.md"), "  合成正文。\n").unwrap();
        fs::write(dir.join("manuscripts/原文.txt"), "旧稿").unwrap();
        dir
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn overlapping_writers_never_share_temporary_bytes_or_touch_legacy_tmp() {
    let temp = Temp::new();
    let path = temp.0.join("chapter.txt");
    let legacy = temp.0.join(".chapter.txt.tmp");
    fs::write(&legacy, b"reserved").unwrap();
    fs::write(&path, b"previous").unwrap();
    let a = StagedText::prepare(&path, "first").unwrap();
    let b = StagedText::prepare(&path, "second").unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"previous");
    a.publish().unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"first");
    b.publish().unwrap();
    assert_eq!(fs::read(&path).unwrap(), b"second");
    assert_eq!(fs::read(&legacy).unwrap(), b"reserved");
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 2);
}

#[test]
fn disk_full_after_partial_write_and_late_destination_conflict_preserve_old_data() {
    let temp = Temp::new();
    let path = temp.0.join("project.json");
    fs::write(&path, b"previous").unwrap();
    let failure = StagedText::write_with(&path, |file| {
        file.write_all(b"partial")?;
        Err(ErrorKind::StorageFull.into())
    });
    assert!(failure.is_err());
    assert_eq!(fs::read(&path).unwrap(), b"previous");
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1);
    let next = temp.0.join("new.json");
    let staged = StagedText::prepare(&next, "new").unwrap();
    fs::create_dir(&next).unwrap();
    assert!(staged.publish().is_err());
    assert!(next.is_dir());
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 2);
}

#[test]
fn interrupted_or_replaced_staging_is_never_published_or_reused() {
    let temp = Temp::new();
    let path = temp.0.join("chapter.md");
    fs::write(&path, b"old").unwrap();
    let staged = StagedText::prepare(&path, "not published").unwrap();
    let partial = fs::read_dir(&temp.0)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p != &path)
        .unwrap();
    fs::rename(&partial, temp.0.join("interrupted.tmp")).unwrap();
    fs::write(&partial, b"unrelated").unwrap();
    assert!(staged.publish().is_err());
    assert_eq!(fs::read(&path).unwrap(), b"old");
    atomic_write_text(&path, "complete").unwrap();
    assert_eq!(fs::read(&partial).unwrap(), b"unrelated");
    assert_eq!(fs::read(&path).unwrap(), b"complete");
}

#[test]
fn unreadable_or_ambiguous_chapter_and_invalid_metadata_stop_before_replacement() {
    let temp = Temp::new();
    let dir = temp.project();
    let original = dir.join("manuscripts/原文.txt");
    let meta = dir.join("project.json");
    let old_meta = fs::read(&meta).unwrap();
    let next = dir.join("chapters/ch_002.md");
    fs::write(&next, [0xff]).unwrap();
    let error = rebuild_manuscripts(&dir).unwrap_err();
    assert!(error.message.contains("第 2 章"));
    assert_eq!(fs::read(&meta).unwrap(), old_meta);
    fs::remove_file(&next).unwrap();
    let duplicate = dir.join("chapters/ch_1.md");
    fs::write(&duplicate, "ambiguous").unwrap();
    assert!(rebuild_manuscripts(&dir).is_err());
    fs::remove_file(duplicate).unwrap();
    for bad in ["{", "[]"] {
        fs::write(&meta, bad).unwrap();
        assert!(rebuild_manuscripts(&dir).is_err());
        assert_eq!(fs::read_to_string(&meta).unwrap(), bad);
    }
    assert_eq!(fs::read_to_string(original).unwrap(), "旧稿");
    assert_eq!(fs::read_dir(dir.join("manuscripts")).unwrap().count(), 1);
}

#[test]
fn changing_chapter_and_competing_rebuild_do_not_publish_a_stale_snapshot() {
    let temp = Temp::new();
    let dir = temp.project();
    let meta = fs::read(dir.join("project.json")).unwrap();
    let result = manuscript::rebuild(&dir, |_, _| {
        assert!(rebuild_manuscripts(&dir).is_err());
        fs::write(dir.join("chapters/ch_001.md"), "changed during rebuild").unwrap();
    });
    assert!(result.is_err());
    assert_eq!(
        fs::read_to_string(dir.join("manuscripts/原文.txt")).unwrap(),
        "旧稿"
    );
    assert_eq!(fs::read(dir.join("project.json")).unwrap(), meta);
    assert_eq!(fs::read_dir(dir.join("manuscripts")).unwrap().count(), 1);
}

#[test]
fn failed_second_stage_leaves_first_target_intact_and_normal_rebuild_keeps_format() {
    let temp = Temp::new();
    let dir = temp.project();
    let original = dir.join("manuscripts/原文.txt");
    let edition = dir.join("manuscripts/全本_第1至1章.txt");
    fs::create_dir(&edition).unwrap();
    assert!(rebuild_manuscripts(&dir).is_err());
    assert_eq!(fs::read_to_string(&original).unwrap(), "旧稿");
    fs::remove_dir(&edition).unwrap();
    let mut raw = Vec::new();
    let text = manuscript_for_export(&dir, |n, s| raw.push((n, s)))
        .unwrap()
        .unwrap();
    assert_eq!(raw, vec![(1, "  合成正文。\n".to_owned())]);
    assert_eq!(
        text,
        "# 《book》（第1～1章连载合集）\n\n---\n\n## 第一章 《第1章》\n\n合成正文。\n\n---\n"
    );
    assert_eq!(fs::read_to_string(original).unwrap(), text);
    assert_eq!(fs::read_to_string(edition).unwrap(), text);
    let meta = fs::read_to_string(dir.join("project.json")).unwrap();
    assert!(meta.ends_with("}\n"));
    assert_eq!(
        serde_json::from_str::<Value>(&meta).unwrap()["latest_chapter"],
        1
    );
}

#[test]
fn chapterless_projects_keep_their_optional_manuscript_but_reject_unreadable_text() {
    let temp = Temp::new();
    let dir = init_project_dir(&temp.0, "book").unwrap();
    let read = || manuscript_for_export(&dir, |_, _| panic!("no chapters"));
    assert_eq!(read().unwrap(), None);
    let path = dir.join("manuscripts/原文.txt");
    fs::write(&path, "既有原文").unwrap();
    assert_eq!(read().unwrap().as_deref(), Some("既有原文"));
    fs::write(&path, [0xff]).unwrap();
    assert!(read().is_err());
}

#[test]
fn thousand_chapter_shelf_matches_fresh_text_after_edits_and_replacements() {
    use crate::display_cache::READS;
    let temp = Temp::new();
    let project = temp.project();
    let chapters = project.join("chapters");
    let text = "雪の音 a b\n".repeat(400);
    let count = text.chars().filter(|c| !c.is_whitespace()).count();
    for n in 1..=1000 {
        fs::write(chapters.join(format!("ch_{n:03}.md")), &text).unwrap();
    }
    let measure = || {
        READS.set(0);
        let start = std::time::Instant::now();
        let ov = build_overview(&project).unwrap();
        println!("chapters={} body_reads={} elapsed={:?}", ov.chapter_count, READS.get(), start.elapsed());
        (ov.total_chars, READS.get())
    };
    assert_eq!(measure(), (count * 1000, 1000));
    let (total, hot) = measure();
    assert_eq!(total, count * 1000);
    #[cfg(target_os = "macos")]
    assert!(hot < 10);
    let path = chapters.join("ch_777.md");
    let time = path.metadata().unwrap().modified().unwrap();
    let replacement = " ".repeat(text.len());
    atomic_write_text(&path, &replacement).unwrap();
    fs::File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
    let (total, changed) = measure();
    assert_eq!(total, count * 999);
    #[cfg(target_os = "macos")]
    assert!(changed < 11);
    let _ = (hot, changed);
    fs::write(&path, &text).unwrap();
    fs::File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
    assert_eq!(measure().0, count * 1000);
    fs::remove_file(path).unwrap();
    assert_eq!(measure().0, count * 999);
    fs::write(project.join("project.json"), r#"{"creation_profile":{"contentLanguage":"en"}}"#).unwrap();
    assert_eq!(measure().0, text.split_whitespace().count() * 999);
}

#[test]
fn index_reloads_evaluation_and_plans_while_exports_use_supplied_text() {
    use crate::novel::chapter_index::{build_chapter_index, chapter_index_from_text};
    let temp = Temp::new();
    let dir = temp.project();
    let bible = json!({});
    let eval = dir.join("chapters/ch_001_eval.json");
    fs::write(&eval, r#"{"readability":{"allClean":false}}"#).unwrap();
    let rows = build_chapter_index(&dir, &bible);
    assert_eq!(rows[0].synopsis, "合成正文。");
    assert!(!rows[0].all_clean);
    fs::write(&eval, r#"{"readability":{"allClean":true}}"#).unwrap();
    let plan = dir.join("batch_plan_001.json");
    fs::write(&plan, r#"{"chapters_plan":[{"chapter_num":1,"synopsis":"新梗概"}]}"#).unwrap();
    let updated = build_chapter_index(&dir, &bible);
    assert_eq!(updated[0].synopsis, "新梗概");
    assert!(updated[0].all_clean);
    fs::remove_file(plan).unwrap();
    let exported = chapter_index_from_text(&dir, &bible, [(1, "# 标题\n\n另一份\n尾声")].into_iter());
    assert_eq!(exported[0].synopsis, "另一份");
    assert_eq!(exported[0].hook_note, "尾声");
    fs::remove_file(&eval).unwrap();
    for data in [bible, json!({"series_title":"变更"})] {
        let raw = fs::read_to_string(dir.join("chapters/ch_001.md")).unwrap();
        let fresh = chapter_index_from_text(&dir, &data, [(1, raw)].into_iter());
        for _ in 0..2 {
            assert_eq!(json!(build_chapter_index(&dir, &data)), json!(fresh));
        }
    }
}

#[test]
fn audio_list_prefers_receipt_and_rechecks_audio_and_script_presence() {
    use crate::audiobook::store::list_project_audiobooks;
    use crate::display_cache::READS;
    let temp = Temp::new();
    let root = temp.project().join("audiobooks/ch_001");
    fs::create_dir_all(&root).unwrap();
    let mp3 = root.join("audio.mp3");
    let script = root.join("script.json");
    let receipt = root.join("receipt.json");
    atomic_write_json(&script, &json!({
        "projectSlug":"book","chapterNum":1,"seriesTitle":"书","title":"剧本","mood":"",
        "targetDurationSec":1,"characters":[],"lines":[]
    })).unwrap();
    let list = || list_project_audiobooks(&temp.0, "book").unwrap();
    assert_eq!(list()[0].title, "剧本");
    fs::write(&mp3, b"fixture").unwrap();
    atomic_write_json(&receipt, &json!({
        "projectSlug":"book","chapterNum":1,"title":"成品","provider":"fixture","mood":"",
        "lineCount":0,"characterCount":0,"durationSec":1.0,"outputMp3":mp3,
        "episodeDir":"","cast":{},"renderedAt":"test"
    })).unwrap();
    READS.set(0);
    let rows = list();
    assert_eq!(rows[0].title, "成品");
    assert!(rows[0].has_script && rows[0].has_mp3);
    assert_eq!(READS.get(), 1);
    fs::remove_file(&mp3).unwrap();
    assert!(!list()[0].has_mp3);
    atomic_write_text(&receipt, "{").unwrap();
    assert_eq!(list()[0].title, "剧本");
    fs::remove_file(&script).unwrap();
    assert!(list().is_empty());
}

#[test]
fn offline_or_invalid_settings_never_select_the_default_book() {
    use crate::security::{config::save_studio_settings,path_policy::{resolve_project_dir, SECRET_SETTINGS_FILE}};
    let temp = Temp::new();
    let project = temp.project();
    let settings = temp.0.join(SECRET_SETTINGS_FILE);
    fs::write(&settings,r#"{"projectsDir":"offline"}"#).unwrap();
    assert!(resolve_project_dir(&temp.0,"book",true).is_err());
    assert!(init_project_dir(&temp.0,"new").is_err());
    assert!(!temp.0.join("offline").exists());
    fs::write(&settings,"{").unwrap();
    assert!(resolve_project_dir(&temp.0,"book",true).is_err());
    assert!(save_studio_settings(&temp.0,Default::default()).is_err());
    assert_eq!(fs::read_to_string(&settings).unwrap(),"{");
    assert!(project.join("chapters/ch_001.md").is_file());
}

#[test]
fn branch_only_publishes_complete_chapters_without_touching_originals() {
    let temp = Temp::new();
    let original = temp.project();
    let chapters = original.join("chapters");
    fs::write(chapters.join("ch_001_eval.json"),"{}").unwrap();
    fs::write(chapters.join("ch_002.md"),"第二章").unwrap();
    fs::write(chapters.join("ch_003.md"),"第三章").unwrap();
    let view = fork_project_branch(&temp.0,"book",2,"fork","note").unwrap();
    assert_eq!(view.chapter_count,2);
    assert_eq!(view.parent_project.as_deref(),Some("book"));
    let target = temp.0.join("projects/fork");
    assert_eq!(fs::read(target.join("chapters/ch_001_eval.json")).unwrap(),b"{}");
    assert!(!target.join("chapters/ch_003.md").exists());
    assert!(fs::read_to_string(target.join("manuscripts/原文.txt")).unwrap().contains("第二章"));
    fs::create_dir(chapters.join("ch_002_eval.json")).unwrap();
    assert!(fork_project_branch(&temp.0,"book",2,"broken","").is_err());
    assert!(!temp.0.join("projects/broken").exists());
    assert_eq!(fs::read_to_string(chapters.join("ch_002.md")).unwrap(),"第二章");
    assert!(fork_project_branch(&temp.0,"book",3,"fork","").is_err());
    assert!(!target.join("chapters/ch_003.md").exists());
}

#[test]
fn voice_operations_stay_on_the_selected_root_even_when_file_names_match() {
    use crate::drama::custom_voices::*;
    let temp = Temp::new();
    temp.project();
    fs::create_dir(temp.0.join("external")).unwrap();
    fs::write(temp.0.join("desktop_settings.json"), r#"{"projectsDir":"external"}"#).unwrap();
    let input = SaveCustomVoiceInput {
        label:"fixture".into(), provider:"local_ref".into(), voice_id:"local".into(),
        language_or_dialect:"zh".into(), gender:None, design_prompt:None, file_name:None,
        base64_audio:Some("ZGF0YQ==".into())
    };
    let saved = save_custom_voice(&temp.0,input).unwrap();
    let rel = saved[0].preview_audio_rel.as_ref().unwrap();
    let other = temp.0.join("projects").join(rel);
    fs::create_dir_all(other.parent().unwrap()).unwrap();
    fs::write(&other,b"other").unwrap();
    let sample = preview_custom_voice_sample(&temp.0,"local").unwrap();
    assert!(sample.audio_data_url.unwrap().ends_with("ZGF0YQ=="));
    assert!(delete_custom_voice(&temp.0,&saved[0].id).unwrap().is_empty());
    assert!(!temp.0.join("external").join(rel).exists());
    assert_eq!(fs::read(&other).unwrap(),b"other");
}
