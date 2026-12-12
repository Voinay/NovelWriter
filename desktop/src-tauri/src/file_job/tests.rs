//! 合成任务模拟排队、取消与提交竞争，以及重启时不确定记录的识别。
use super::*;
use std::fs;
pub(super) struct Temp(pub(super) PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
pub(super) fn fixture() -> (Temp, Arc<Job>) {
    let root = std::env::temp_dir().join(format!(
        "file-job-{:x}",
        RandomState::new().build_hasher().finish()
    ));
    fs::create_dir(&root).unwrap();
    let dir = root.clone();
    (
        Temp(root),
        Job::new("pack", Box::new(move || Ok(dir.clone()))),
    )
}
#[test]
fn paused_then_cancelled_job_never_starts() {
    let (_dir, j) = fixture();
    j.change("pause").unwrap();
    assert!(!j.start().unwrap());
    assert_eq!(
        j.snapshot(Instant::now() + Duration::from_secs(300)).phase,
        "paused"
    );
    j.change("resume").unwrap();
    j.change("cancel").unwrap();
    assert!(j.start().is_err());
}
#[test]
fn cancellation_after_copy_preserves_destination() {
    let (dir, j) = fixture();
    let dest = dir.0.join("archive");
    fs::write(&dest, "old").unwrap();
    assert!(j.start().unwrap());
    let result: Result<(), TestError> = j.execute(|| {
        let tmp = dir.0.join("copy");
        fs::write(&tmp, "new").unwrap();
        j.change("cancel").unwrap();
        commit().map_err(TestError::job_error)?;
        fs::rename(tmp, &dest).unwrap();
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(fs::read_to_string(dest).unwrap(), "old");
    assert!(journal::review(&dir.0, None).unwrap().is_empty());
    assert!(checkpoint(0, 1).is_ok());
}
#[test]
fn timeout_revokes_publish_but_progress_keeps_it_alive() {
    let (_dir, j) = fixture();
    j.start().unwrap();
    assert_eq!(
        j.snapshot(Instant::now() + Duration::from_secs(59)).phase,
        "running"
    );
    assert_eq!(
        j.snapshot(Instant::now() + Duration::from_secs(61)).phase,
        "stopping"
    );
    assert!(j.enter_commit().is_err());
}
#[test]
fn interrupted_commit_reappears_after_restart_and_ack_never_replays() {
    let (dir, j) = fixture();
    j.start().unwrap();
    j.enter_commit().unwrap();
    assert!(j.change("cancel").is_err());
    assert_eq!(
        j.snapshot(Instant::now() + Duration::from_secs(31)).phase,
        "checking"
    );
    let id = j.id.clone();
    assert!(journal::review(&dir.0, Some(&id)).unwrap().is_empty());
    drop(j);
    let rows = journal::review(&dir.0, None).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, id);
    assert_eq!(journal::review(&dir.0, Some("../other")).unwrap().len(), 1);
    assert!(journal::review(&dir.0, Some(&id)).unwrap().is_empty());
    assert!(journal::review(&dir.0, None).unwrap().is_empty());
}
#[derive(Debug)]
struct TestError;
impl FromJobError for TestError {
    fn job_error(_: String) -> Self {
        Self
    }
}
#[test]
fn success_retires_marker_and_preserves_counters() {
    let (dir, j) = fixture();
    j.start().unwrap();
    j.execute(|| -> Result<(), TestError> {
        checkpoint(4096, 1).unwrap();
        commit().unwrap();
        Ok(())
    })
    .unwrap();
    assert_eq!(j.snapshot(Instant::now()).bytes, 4096);
    assert!(journal::review(&dir.0, None).unwrap().is_empty());
}

#[test]
fn cancelled_after_both_archives_are_staged_preserves_prior_pair() {
    use crate::files::project_archive::export_ai_canvas_bundle;
    let (dir, _) = fixture();
    let project = crate::novel::storage::init_project_dir(&dir.0, "book").unwrap();
    let chapter = project.join("chapters/ch_001.md");
    fs::write(&chapter, "合成正文第一版").unwrap();
    let old = export_ai_canvas_bundle(&dir.0, "book", None).unwrap();
    let before = fs::read(&old.aicanvas_path).unwrap();
    let assets = fs::read(&old.aicassets_path).unwrap();
    fs::write(&chapter, "合成正文第二版").unwrap();
    let root = dir.0.clone();
    let job = Job::new(
        "pack",
        Box::new(move || {
            ACTIVE.with(|a| a.borrow().as_ref().unwrap().change("cancel"))?;
            Ok(root.clone())
        }),
    );
    job.start().unwrap();
    let result = job.execute(|| export_ai_canvas_bundle(&dir.0, "book", None));
    assert!(matches!(result,Err(ref error) if error.message.contains("已取消")));
    assert_eq!(fs::read(&old.aicanvas_path).unwrap(), before);
    assert_eq!(fs::read(&old.aicassets_path).unwrap(), assets);
    assert!(fs::read_dir(old.export_dir).unwrap().all(|e| !e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .ends_with(".publishing")));
    assert!(journal::review(&dir.0, None).unwrap().is_empty());
}

#[test]
fn marker_cleanup_error_preserves_successful_receipt() {
    let (dir, j) = fixture();
    j.start().unwrap();
    let result = j.execute(|| -> Result<_, TestError> {
        commit().unwrap();
        let path = dir
            .0
            .join("file-job-checks-v1")
            .join(format!("pack-{}.check", j.id));
        fs::rename(&path, path.with_extension("moved")).unwrap();
        Ok("verified receipt")
    });
    assert_eq!(result.unwrap(), "verified receipt");
    assert_eq!(j.snapshot(Instant::now()).phase, "review");
}

#[test]
fn dropping_observer_revokes_only_precommit_work() {
    let (_first, pre) = fixture();
    let (_second, submitted) = fixture();
    let a = Registration::new(&pre).unwrap();
    let b = Registration::new(&submitted).unwrap();
    pre.start().unwrap();
    submitted.start().unwrap();
    submitted.enter_commit().unwrap();
    drop((a, b));
    assert!(pre.enter_commit().is_err());
    assert_eq!(submitted.snapshot(Instant::now()).phase, "committing");
    let jobs = JOBS.lock().unwrap();
    assert!(!jobs.contains_key(&pre.id) && !jobs.contains_key(&submitted.id));
}

#[test]
fn cancelled_archive_scan_never_returns_a_partial_playlist() {
    let (dir, job) = fixture();
    let root = dir.0.join("project");
    let chapter = root.join("audiobooks/ch_001");
    fs::create_dir_all(&chapter).unwrap();
    fs::write(chapter.join("script.json"), r#"{"lines":[{}]}"#).unwrap();
    fs::write(chapter.join("latest.mp3"), [1; 4096]).unwrap();
    job.start().unwrap();
    let result: crate::response::AppResult<()> = job.execute(|| {
        job.change("cancel").unwrap();
        let material = crate::files::archive_audiobook::load_project_audiobook_chapters(&root);
        assert!(material.is_err());
        Ok(())
    });
    assert!(result.is_err());
}

#[test]
fn scan_deadline_ignores_late_results_and_does_not_time_out_writes_early() {
    let (_tmp, writer) = fixture();
    let scan = Job::new("scan", Box::new(|| panic!("no marker for reads")));
    writer.start().unwrap();
    scan.start().unwrap();
    let result: crate::response::AppResult<u32> = scan.execute(|| {
        checkpoint(0, 1).unwrap();
        let late = Instant::now() + Duration::from_secs(11);
        assert_eq!(writer.snapshot(late).phase, "running");
        assert_eq!(scan.snapshot(late).phase, "stopping");
        assert!(checkpoint(0, 1).is_err());
        Ok(123)
    });
    assert!(result.is_err());
}

#[test]
fn cancel_or_competing_destination_during_branch_commit_does_not_replace_a_project() {
    use crate::novel::{
        detail::list_projects,
        storage::{fork_project_branch, init_project_dir},
    };
    let (dir, _) = fixture();
    let project = init_project_dir(&dir.0, "book").unwrap();
    let path = project.join("chapters/ch_001.md");
    fs::write(&path, "原稿").unwrap();
    let target = dir.0.join("projects/branch");
    for cancel in [true, false] {
        let root = dir.0.clone();
        let job = Job::new(
            "branch",
            Box::new(move || {
                if cancel {
                    ACTIVE.with(|a| a.borrow().as_ref().unwrap().change("cancel"))?;
                } else {
                    fs::create_dir(root.join("projects/branch")).unwrap();
                }
                Ok(root.clone())
            }),
        );
        job.start().unwrap();
        assert!(job
            .execute(|| fork_project_branch(&dir.0, "book", 1, "branch", "test"))
            .is_err());
        if cancel {
            assert!(!target.exists());
            assert_eq!(list_projects(&dir.0).unwrap().len(), 1);
        } else {
            assert_eq!(fs::read_dir(&target).unwrap().count(), 0);
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), "原稿");
    }
}

#[test]
fn occupied_export_lock_fails_before_writing_and_is_reusable() {
    use crate::files::project_archive::export_ai_canvas_bundle;
    let (dir, _) = fixture();
    let project = crate::novel::storage::init_project_dir(&dir.0, "book").unwrap();
    fs::write(project.join("chapters/ch_001.md"), "合成一").unwrap();
    let old = export_ai_canvas_bundle(&dir.0, "book", None).unwrap();
    let bytes = fs::read(&old.aicanvas_path).unwrap();
    let lock = fs::File::options()
        .read(true)
        .write(true)
        .open(project.join("state/ai_canvas_export_v4.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    fs::write(project.join("chapters/ch_001.md"), "合成二").unwrap();
    let result = export_ai_canvas_bundle(&dir.0, "book", None);
    assert!(matches!(result,Err(ref error) if error.message.contains("导出锁")));
    assert_eq!(fs::read(&old.aicanvas_path).unwrap(), bytes);
    drop(lock);
    export_ai_canvas_bundle(&dir.0, "book", None).unwrap();
}

#[test]
fn branch_after_process_exit_is_complete_and_never_replayed() {
    use crate::novel::storage::{fork_project_branch, init_project_dir};
    const FLAG: &str = "NW_TEST_BRANCH_EXIT";
    if std::env::var_os(FLAG).is_some() {
        let root = std::env::current_dir().unwrap();
        let work = root.clone();
        let job = Job::new("branch", Box::new(move || Ok(work.clone())));
        job.start().unwrap();
        job.execute(|| -> crate::response::AppResult<()> {
            fork_project_branch(&root, "book", 1, "fork", "")?;
            std::process::exit(74);
        })
        .unwrap();
        panic!("child unexpectedly returned");
    }
    let (dir, _) = fixture();
    let src = init_project_dir(&dir.0, "book").unwrap();
    let chapter = "chapters/ch_001.md";
    fs::write(src.join(chapter), "分支合成文本").unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .arg("branch_after_process_exit_is_complete")
        .env(FLAG, "1")
        .current_dir(&dir.0)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(74));
    let review = journal::review(&dir.0, None).unwrap();
    assert_eq!(review.len(), 1);
    assert_eq!(review[0].kind, "branch");
    assert!(journal::review(&dir.0, Some(&review[0].id))
        .unwrap()
        .is_empty());
    assert_eq!(
        fs::read_to_string(src.join(chapter)).unwrap(),
        "分支合成文本"
    );
    assert_eq!(
        fs::read_to_string(dir.0.join("projects/fork").join(chapter)).unwrap(),
        "分支合成文本"
    );
    assert!(fork_project_branch(&dir.0, "book", 1, "fork", "").is_err());
}

#[test]
fn failed_branch_stage_can_be_identified_without_replaying_or_deleting_it() {
    use crate::novel::storage::{fork_project_branch, init_project_dir};
    let (root, _) = fixture();
    let src = init_project_dir(&root.0, "book").unwrap();
    fs::write(src.join("story_bible.json"), b"{broken").unwrap();
    let dir = root.0.clone();
    let job = Job::new("branch", Box::new(move || Ok(dir.clone())));
    job.start().unwrap();
    assert!(job
        .execute(|| fork_project_branch(&root.0, "book", 1, "fork", ""))
        .is_err());
    assert_eq!(job.snapshot(Instant::now()).phase, "review");
    drop(job);
    let rows = journal::review(&root.0, None).unwrap();
    assert_eq!(rows.len(), 1);
    let parent = root.0.join("projects");
    let stage = parent.join(format!(".nw-fork-{}", rows[0].id));
    assert!(stage.join("fork").is_dir());
    assert!(!parent.join("fork").exists());
    assert!(journal::review(&root.0, Some(&rows[0].id)).unwrap().is_empty());
    assert!(stage.join("fork").is_dir());
    assert_eq!(fs::read(src.join("story_bible.json")).unwrap(), b"{broken");
}
