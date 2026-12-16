use std::sync::{
    Mutex,
    atomic::{AtomicUsize, Ordering},
};

use storage::{Episode, Repository};
use tempfile::TempDir;

use super::*;

fn manifest_checkpoint(job: &QueuedJob) -> ManifestCheckpoint {
    let bytes = std::fs::read(&job.manifest_path).unwrap();
    let manifest: core_types::Manifest = serde_json::from_slice(&bytes).unwrap();
    serde_json::from_value(manifest.metadata[MANIFEST_CHECKPOINT_KEY].clone()).unwrap()
}

#[tokio::test]
async fn deleting_a_job_is_scoped_to_its_queue_entry_and_rejects_active_work() {
    let (_temp, _db, manager) = fixture().await;
    let selected = manager.enqueue(request(&["ep-1"], 0)).await.unwrap();
    let other = manager.enqueue(request(&["ep-1"], 0)).await.unwrap();
    let id = &selected.job_ids[0];
    let scope = RunScope::Job(id.clone());
    let job = manager.queue.ready(&scope).await.unwrap().remove(0);
    let claim = manager.queue.claim(&job).await.unwrap().unwrap();
    assert!(matches!(
        manager.delete_job(id).await,
        Err(PipelineError::DeleteActiveJob)
    ));

    manager
        .queue
        .finish(&claim, Ok(StageOutcome::Advance(Vec::new())))
        .await
        .unwrap();
    manager.queue.sync_manifest(id).await.unwrap();
    manager.delete_job(id).await.unwrap();

    let remaining = manager.jobs(&RunScope::All).await.unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].event.job_id, other.job_ids[0]);
    assert!(job.manifest_path.is_file());
    assert!(manager.queue.claim(&job).await.unwrap().is_none());
    assert!(manager.enqueue(request(&["ep-1"], 0)).await.is_ok());
}

#[tokio::test]
async fn replays_a_manifest_after_crash_between_commit_and_rename() {
    let (temp, db, manager) = fixture().await;
    let batch = manager.enqueue(request(&["ep-1"], 0)).await.unwrap();
    let scope = RunScope::Batch(batch.batch_id);
    let job = manager.queue.ready(&scope).await.unwrap().remove(0);
    let job = manager.queue.claim(&job).await.unwrap().unwrap();
    let updated = manager
        .queue
        .finish(&job, Ok(StageOutcome::Advance(Vec::new())))
        .await
        .unwrap();
    assert_eq!(updated.event.stage, Stage::Ingest);
    assert_eq!(updated.last_completed_stage, Some(Stage::Download));
    assert!(!updated.manifest_path.exists());
    assert!(manager.queue.ready(&scope).await.unwrap().is_empty());

    let reopened = PipelineManager::open(&db, &temp.path().join("jobs"), 2)
        .await
        .unwrap();
    let mock = Arc::new(Mock::default());
    reopened
        .run(scope.clone(), Arc::clone(&mock))
        .await
        .unwrap();
    let final_job = &reopened.jobs(&scope).await.unwrap()[0];
    assert_eq!(mock.calls.lock().unwrap()[0].1, Stage::Ingest);
    let checkpoint = manifest_checkpoint(final_job);
    assert_eq!(checkpoint.last_completed_stage, Some(Stage::Upload));
    assert_eq!(checkpoint.next_stage, None);
    assert_eq!(checkpoint.status, JobStatus::AutoApprove);
}

struct FailsOnce(AtomicUsize);

impl StageRunner for FailsOnce {
    async fn run_stage(
        &self,
        job: QueuedJob,
        _: StageProgress,
    ) -> Result<StageOutcome, StageError> {
        if job.event.stage == Stage::Match && self.0.fetch_add(1, Ordering::SeqCst) == 0 {
            return Err(io::Error::other("simulated matcher failure").into());
        }
        Ok(StageOutcome::Advance(Vec::new()))
    }
}

#[tokio::test]
async fn failed_stage_can_resume_from_the_last_committed_stage() {
    let (_temp, db, manager) = fixture().await;
    let id = manager
        .enqueue(request(&["ep-1"], 0))
        .await
        .unwrap()
        .job_ids
        .remove(0);
    let scope = RunScope::Job(id.clone());
    manager
        .run(scope.clone(), Arc::new(FailsOnce(AtomicUsize::new(0))))
        .await
        .unwrap();
    let failed = &manager.jobs(&scope).await.unwrap()[0];
    assert_eq!(failed.event.status, JobStatus::Failed);
    assert_eq!(failed.event.stage, Stage::Match);
    assert_eq!(failed.last_completed_stage, Some(Stage::Ingest));
    let checkpoint = manifest_checkpoint(failed);
    assert_eq!(checkpoint.next_stage, Some(Stage::Match));
    assert_eq!(checkpoint.last_completed_stage, Some(Stage::Ingest));
    let repository = Repository::open(db).await.unwrap();
    assert_eq!(
        repository
            .get_job(&id)
            .await
            .unwrap()
            .unwrap()
            .checkpoint
            .error
            .as_deref(),
        Some("simulated matcher failure")
    );

    manager.resume(&id).await.unwrap();
    let mock = Arc::new(Mock::default());
    manager.run(scope.clone(), Arc::clone(&mock)).await.unwrap();
    assert_eq!(mock.calls.lock().unwrap()[0].1, Stage::Match);
    assert_eq!(
        manifest_checkpoint(&manager.jobs(&scope).await.unwrap()[0]).status,
        JobStatus::AutoApprove
    );
}

#[tokio::test]
async fn rebuild_runs_only_build_audio_and_audit_after_manual_edl_changes() {
    let (_temp, _db, manager) = fixture().await;
    let id = manager
        .enqueue(request(&["ep-1"], 0))
        .await
        .unwrap()
        .job_ids
        .remove(0);
    let scope = RunScope::Job(id.clone());
    assert!(matches!(
        manager.rebuild_audio_only(&id).await,
        Err(PipelineError::AudioNotReady(_))
    ));
    manager
        .run(scope.clone(), Arc::new(Mock::default()))
        .await
        .unwrap();
    let job = manager.jobs(&scope).await.unwrap().remove(0);
    let edl = job.manifest_path.with_file_name("edl.json");
    std::fs::write(&edl, "manual edit").unwrap();
    let mut manifest: core_types::Manifest =
        serde_json::from_slice(&std::fs::read(&job.manifest_path).unwrap()).unwrap();
    manifest.artifacts.insert("edl".into(), edl.clone());
    std::fs::write(&job.manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();

    manager.rebuild_audio_only(&id).await.unwrap();
    let reset = manifest_checkpoint(&job);
    assert!(reset.audio_only);
    assert_eq!(reset.last_completed_stage, Some(Stage::Calibrate));
    assert_eq!(reset.next_stage, Some(Stage::BuildAudio));
    let mock = Arc::new(Mock::default());
    manager.run(scope.clone(), Arc::clone(&mock)).await.unwrap();
    let calls: Vec<_> = mock
        .calls
        .lock()
        .unwrap()
        .iter()
        .map(|(_, stage)| *stage)
        .collect();
    assert_eq!(calls, [Stage::BuildAudio, Stage::Audit]);
    assert_eq!(std::fs::read_to_string(edl).unwrap(), "manual edit");
    let finished = &manager.jobs(&scope).await.unwrap()[0];
    assert_eq!(
        manifest_checkpoint(finished).last_completed_stage,
        Some(Stage::Audit)
    );
    let manifest: core_types::Manifest =
        serde_json::from_slice(&std::fs::read(&finished.manifest_path).unwrap()).unwrap();
    assert!(manifest.artifacts.contains_key("edl"));
    assert_eq!(finished.event.status, JobStatus::AutoApprove);
}

async fn fixture() -> (TempDir, PathBuf, PipelineManager) {
    let temp = tempfile::tempdir().unwrap();
    let db = temp.path().join("test.db");
    let repo = Repository::open(&db).await.unwrap();
    for number in 1..=5 {
        repo.upsert_episode(&Episode {
            id: format!("ep-{number}"),
            arc: "arc-a".into(),
            episode_number: number,
            title: number.to_string(),
            original_episode_numbers: vec![number],
        })
        .await
        .unwrap();
    }
    drop(repo);
    let manager = PipelineManager::open(&db, &temp.path().join("jobs"), 2)
        .await
        .unwrap();
    (temp, db, manager)
}

fn request(ids: &[&str], priority: i64) -> BatchRequest {
    BatchRequest {
        episodes: EpisodeSelection::Episodes(ids.iter().map(|id| id.to_string()).collect()),
        studio: "AniLibria".into(),
        priority,
    }
}

#[tokio::test]
async fn batches_are_atomic_and_arc_is_in_episode_order() {
    let (_temp, db, manager) = fixture().await;
    assert!(
        matches!(manager.enqueue(request(&["ep-1", "missing"], 0)).await,
        Err(PipelineError::UnknownEpisode(id)) if id == "missing")
    );
    assert!(manager.jobs(&RunScope::All).await.unwrap().is_empty());
    let batch = manager
        .enqueue(BatchRequest {
            episodes: EpisodeSelection::Arc("arc-a".into()),
            studio: " AniDUB ".into(),
            priority: 3,
        })
        .await
        .unwrap();
    let jobs = manager
        .jobs(&RunScope::Batch(batch.batch_id.clone()))
        .await
        .unwrap();
    assert_eq!(
        jobs.iter()
            .map(|job| job.episode_id.as_str())
            .collect::<Vec<_>>(),
        ["ep-1", "ep-2", "ep-3", "ep-4", "ep-5"]
    );
    assert!(
        jobs.iter()
            .all(|job| job.studio == "AniDUB" && job.priority == 3)
    );
    assert_eq!(
        jobs.iter()
            .map(|job| job.event.job_id.clone())
            .collect::<Vec<_>>(),
        batch.job_ids
    );
    let repo = Repository::open(db).await.unwrap();
    assert_eq!(repo.jobs_in_batch(&batch.batch_id).await.unwrap().len(), 5);
    assert_eq!(
        manager
            .enqueue(request(&["ep-1", "ep-1"], 0))
            .await
            .unwrap()
            .job_ids
            .len(),
        1
    );
}

#[derive(Default)]
struct Mock {
    active: [AtomicUsize; 3],
    peaks: [AtomicUsize; 3],
    calls: Mutex<Vec<(String, Stage)>>,
    wait_once: AtomicUsize,
}

impl StageRunner for Mock {
    async fn run_stage(
        &self,
        job: QueuedJob,
        progress: StageProgress,
    ) -> Result<StageOutcome, StageError> {
        let stage = job.event.stage;
        self.calls
            .lock()
            .unwrap()
            .push((job.episode_id.clone(), stage));
        let group = match stage {
            Stage::Download => 0,
            Stage::Upload => 2,
            _ => 1,
        };
        let active = self.active[group].fetch_add(1, Ordering::SeqCst) + 1;
        self.peaks[group].fetch_max(active, Ordering::SeqCst);
        progress.report(50.0);
        time::sleep(Duration::from_millis(50)).await;
        self.active[group].fetch_sub(1, Ordering::SeqCst);
        if job.episode_id == "ep-5"
            && stage == Stage::Ingest
            && self.wait_once.fetch_add(1, Ordering::SeqCst) == 0
        {
            return Ok(StageOutcome::WaitUserTrack(vec![QaIssue {
                code: "TRACK".into(),
                message: "Choose an audio track".into(),
                timestamp_ms: Some(15),
            }]));
        }
        Ok(StageOutcome::Advance(Vec::new()))
    }
}

#[tokio::test]
async fn pools_are_independent_and_events_and_checkpoints_follow_the_stage() {
    let (_temp, db, manager) = fixture().await;
    let mut events = manager.subscribe();
    let batch = manager
        .enqueue(request(&["ep-1", "ep-2", "ep-3", "ep-4"], 0))
        .await
        .unwrap();
    let mock = Arc::new(Mock::default());
    manager.run(RunScope::All, Arc::clone(&mock)).await.unwrap();
    assert_eq!(
        mock.peaks
            .each_ref()
            .map(|value| value.load(Ordering::SeqCst)),
        [2, 2, 1]
    );
    for id in &batch.job_ids {
        let repo = Repository::open(&db).await.unwrap();
        let job = repo.get_job(id).await.unwrap().unwrap();
        assert_eq!(job.checkpoint.status, JobStatus::AutoApprove);
        assert_eq!(job.checkpoint.progress_pct, 100.0);
        assert_eq!(job.checkpoint.stage, "upload");
    }
    let mut seen = Vec::new();
    while let Ok(event) = events.try_recv() {
        seen.push(event);
    }
    for id in batch.job_ids {
        let events: Vec<_> = seen.iter().filter(|event| event.job_id == id).collect();
        assert_eq!(events.first().unwrap().status, JobStatus::Pending);
        assert_eq!(events.last().unwrap().status, JobStatus::AutoApprove);
        assert!(
            events
                .windows(2)
                .all(|pair| pair[0].progress_pct <= pair[1].progress_pct)
        );
        assert!(events.iter().any(|event| event.status == JobStatus::Running
            && event.progress_pct == Stage::Download.overall(50.0)));
    }
}

#[tokio::test]
async fn controls_and_wait_user_track_persist_across_manager_reopen() {
    let (temp, db, manager) = fixture().await;
    let ids = manager
        .enqueue(request(&["ep-1", "ep-2", "ep-3", "ep-5"], 0))
        .await
        .unwrap()
        .job_ids;
    manager.pause(&ids[0]).await.unwrap();
    manager.cancel(&ids[1]).await.unwrap();
    manager.reprioritize(&ids[3], 10).await.unwrap();
    let reopened = PipelineManager::open(&db, &temp.path().join("jobs"), 1)
        .await
        .unwrap();
    let queue = reopened.jobs(&RunScope::All).await.unwrap();
    assert_eq!(queue[0].event.job_id, ids[3]);
    assert_eq!(queue[1].event.queue_state, QueueState::Paused);
    assert_eq!(queue[2].event.queue_state, QueueState::Cancelled);

    let mock = Arc::new(Mock::default());
    reopened
        .run(RunScope::All, Arc::clone(&mock))
        .await
        .unwrap();
    let waiting = &reopened.jobs(&RunScope::Job(ids[3].clone())).await.unwrap()[0];
    assert_eq!(waiting.event.stage, Stage::Ingest);
    assert_eq!(waiting.event.status, JobStatus::WaitUserTrack);
    assert_eq!(waiting.event.queue_state, QueueState::Paused);
    assert_eq!(mock.peaks[1].load(Ordering::SeqCst), 1);
    let repo = Repository::open(&db).await.unwrap();
    assert_eq!(repo.qa_issues(&ids[3]).await.unwrap()[0].code, "TRACK");
    reopened.resume(&ids[3]).await.unwrap();
    reopened.resume(&ids[0]).await.unwrap();
    assert!(matches!(
        reopened.resume(&ids[1]).await,
        Err(PipelineError::InvalidControl { .. })
    ));
    reopened
        .run(RunScope::All, Arc::clone(&mock))
        .await
        .unwrap();
    assert!(repo.qa_issues(&ids[3]).await.unwrap().is_empty());
    let calls = mock.calls.lock().unwrap();
    assert!(!calls.iter().any(|(episode, _)| episode == "ep-2"));
    assert_eq!(
        calls
            .iter()
            .filter(|(episode, stage)| episode == "ep-5" && *stage == Stage::Download)
            .count(),
        1
    );
    assert_eq!(
        calls
            .iter()
            .filter(|(episode, stage)| episode == "ep-5" && *stage == Stage::Ingest)
            .count(),
        2
    );
}

struct BlockingStage {
    started: Semaphore,
    release: Semaphore,
    finished: AtomicUsize,
}

#[tokio::test]
async fn a_reopened_worker_retries_an_interrupted_stage() {
    let (temp, db, manager) = fixture().await;
    let batch = manager.enqueue(request(&["ep-1"], 0)).await.unwrap();
    let scope = RunScope::Batch(batch.batch_id);
    let interrupted = Arc::new(BlockingStage {
        started: Semaphore::new(0),
        release: Semaphore::new(0),
        finished: AtomicUsize::new(0),
    });
    let worker = {
        let manager = manager.clone();
        let runner = Arc::clone(&interrupted);
        let scope = scope.clone();
        tokio::spawn(async move { manager.run(scope, runner).await })
    };
    time::timeout(Duration::from_secs(5), interrupted.started.acquire())
        .await
        .unwrap()
        .unwrap()
        .forget();
    worker.abort();
    assert!(worker.await.unwrap_err().is_cancelled());

    let reopened = PipelineManager::open(&db, &temp.path().join("jobs"), 1)
        .await
        .unwrap();
    let mock = Arc::new(Mock::default());
    reopened
        .run(scope.clone(), Arc::clone(&mock))
        .await
        .unwrap();
    let jobs = reopened.jobs(&scope).await.unwrap();
    assert_eq!(jobs[0].event.status, JobStatus::AutoApprove);
    let stages: Vec<_> = mock
        .calls
        .lock()
        .unwrap()
        .iter()
        .map(|(_, stage)| *stage)
        .collect();
    assert_eq!(stages, Stage::ALL);
}

impl StageRunner for BlockingStage {
    async fn run_stage(
        &self,
        _job: QueuedJob,
        _progress: StageProgress,
    ) -> Result<StageOutcome, StageError> {
        self.started.add_permits(1);
        self.release.acquire().await.unwrap().forget();
        self.finished.fetch_add(1, Ordering::SeqCst);
        Ok(StageOutcome::Advance(Vec::new()))
    }
}

#[tokio::test]
async fn active_pause_checkpoints_and_active_cancel_interrupts_the_stage() {
    let (temp, db, manager) = fixture().await;
    let ids = manager
        .enqueue(request(&["ep-1", "ep-2"], 0))
        .await
        .unwrap()
        .job_ids;
    let controls = PipelineManager::open(&db, &temp.path().join("jobs"), 1)
        .await
        .unwrap();
    let runner = Arc::new(BlockingStage {
        started: Semaphore::new(0),
        release: Semaphore::new(0),
        finished: AtomicUsize::new(0),
    });
    for (action, id) in [("pause", &ids[0]), ("cancel", &ids[1])] {
        let worker = {
            let manager = manager.clone();
            let runner = Arc::clone(&runner);
            let id = id.clone();
            tokio::spawn(async move { manager.run(RunScope::Job(id), runner).await })
        };
        time::timeout(Duration::from_secs(5), runner.started.acquire())
            .await
            .unwrap()
            .unwrap()
            .forget();
        assert!(matches!(
            controls.run(RunScope::All, Arc::new(Mock::default())).await,
            Err(PipelineError::WorkerBusy)
        ));
        if action == "pause" {
            controls.pause(id).await.unwrap();
            runner.release.add_permits(1);
        } else {
            controls.cancel(id).await.unwrap();
        }
        time::timeout(Duration::from_secs(5), worker)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }
    let jobs = controls.jobs(&RunScope::All).await.unwrap();
    assert_eq!(runner.finished.load(Ordering::SeqCst), 1);
    assert_eq!(
        (jobs[0].event.stage, jobs[0].event.queue_state),
        (Stage::Ingest, QueueState::Paused)
    );
    assert_eq!(
        (jobs[1].event.stage, jobs[1].event.queue_state),
        (Stage::Download, QueueState::Cancelled)
    );
}

#[test]
fn verdict_from_audit_promotes_only_when_risky_cuts_drop_to_zero() {
    assert!(matches!(
        verdict_from_audit(93, 0, true),
        FinalVerdict::AutoApprove
    ));
    assert!(matches!(
        verdict_from_audit(95, 1, true),
        FinalVerdict::NeedsReview
    ));
    assert!(matches!(
        verdict_from_audit(86, 0, true),
        FinalVerdict::NeedsReview
    ));
    assert!(matches!(
        verdict_from_audit(69, 0, true),
        FinalVerdict::Failed
    ));
}
