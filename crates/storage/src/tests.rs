use super::*;

fn episode() -> Episode {
    Episode {
        id: "romance-dawn-1".into(),
        arc: "Romance Dawn".into(),
        episode_number: 1,
        title: "Romance Dawn 1".into(),
        original_episode_numbers: vec![1, 2],
    }
}

async fn queued_job() -> Repository {
    let repo = Repository::in_memory().await.unwrap();
    repo.upsert_episode(&episode()).await.unwrap();
    repo.enqueue_job(
        "job",
        "batch",
        &episode().id,
        "fetch",
        "jobs/job/manifest.json",
    )
    .await
    .unwrap();
    repo
}

fn checkpoint() -> JobCheckpoint {
    JobCheckpoint {
        status: JobStatus::NeedsReview,
        stage: "audit".into(),
        progress_pct: 85.5,
        manifest_path: "jobs/job/audit/manifest.json".into(),
        error: Some("Review needed at 15 seconds".into()),
    }
}

#[tokio::test]
async fn migrations_enable_foreign_keys_and_create_catalog() {
    let repo = Repository::in_memory().await.unwrap();
    let mode: String = sqlx::query_scalar("PRAGMA journal_mode")
        .fetch_one(&repo.pool)
        .await
        .unwrap();
    assert_eq!(mode, "memory");
    let err = repo
        .enqueue_job("job", "batch", "missing", "fetch", "manifest.json")
        .await
        .unwrap_err();
    assert!(
        matches!(err, StorageError::Database(sqlx::Error::Database(ref e))
        if e.is_foreign_key_violation())
    );

    let mut entry = episode();
    repo.upsert_episode(&entry).await.unwrap();
    assert_eq!(
        repo.get_episode(&entry.id).await.unwrap(),
        Some(entry.clone())
    );
    assert_eq!(
        repo.episodes_for_original(2).await.unwrap(),
        vec![entry.clone()]
    );

    entry.original_episode_numbers = vec![3];
    repo.upsert_episode(&entry).await.unwrap();
    assert!(repo.episodes_for_original(2).await.unwrap().is_empty());
    assert_eq!(
        repo.episodes_for_original(3).await.unwrap(),
        vec![entry.clone()]
    );

    let invalid = Episode {
        title: "This change should roll back".into(),
        original_episode_numbers: vec![4, 0],
        ..entry.clone()
    };
    assert!(repo.upsert_episode(&invalid).await.is_err());
    assert_eq!(repo.get_episode(&entry.id).await.unwrap(), Some(entry));
}

#[tokio::test]
async fn checkpoint_updates_atomically_and_rejects_stale_revisions() {
    let repo = queued_job().await;
    let queued = repo.jobs_in_batch("batch").await.unwrap();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].checkpoint.status, JobStatus::Pending);
    assert_eq!(queued[0].checkpoint.progress_pct, 0.0);
    assert!(
        repo.jobs_in_batch("another-batch")
            .await
            .unwrap()
            .is_empty()
    );

    let next = checkpoint();
    let competing = JobCheckpoint {
        status: JobStatus::Failed,
        ..next.clone()
    };
    let (first, second) = tokio::join!(
        repo.update_checkpoint("job", 0, &next),
        repo.update_checkpoint("job", 0, &competing),
    );
    let (winner, loser) = if first.is_ok() {
        assert_eq!(first.unwrap(), 1);
        (next, second)
    } else {
        assert_eq!(second.unwrap(), 1);
        (competing, first)
    };
    assert!(matches!(
        loser,
        Err(StorageError::CheckpointConflict { .. })
    ));
    let job = repo.get_job("job").await.unwrap().unwrap();
    assert_eq!(job.checkpoint, winner);
    assert_eq!(job.revision, 1);
    assert!(job.updated_at >= job.created_at);
}

#[tokio::test]
async fn qa_replacement_and_checkpoint_share_one_transaction() {
    let repo = queued_job().await;
    let issue = QaIssue {
        code: "cut".into(),
        message: "Review the cut".into(),
        timestamp_ms: Some(15_000),
    };
    let next = checkpoint();
    let revision = repo
        .update_checkpoint_with_qa("job", 0, &next, "match", std::slice::from_ref(&issue))
        .await
        .unwrap();
    let revision = repo
        .update_checkpoint_with_qa(
            "job",
            revision,
            &next,
            "audit",
            std::slice::from_ref(&issue),
        )
        .await
        .unwrap();
    let saved = repo.qa_issues("job").await.unwrap();
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[1].stage, "audit");
    assert_eq!(saved[1].timestamp_ms, issue.timestamp_ms);

    let invalid = QaIssue {
        timestamp_ms: Some(u64::MAX),
        ..issue.clone()
    };
    let failed = JobCheckpoint {
        status: JobStatus::Failed,
        ..next.clone()
    };
    let err = repo
        .update_checkpoint_with_qa("job", revision, &failed, "audit", &[issue, invalid])
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        StorageError::IssueTimestampOutOfRange(u64::MAX)
    ));
    assert_eq!(repo.qa_issues("job").await.unwrap(), saved);
    let job = repo.get_job("job").await.unwrap().unwrap();
    assert_eq!(job.revision, revision);
    assert_eq!(job.checkpoint, next);
    repo.update_checkpoint_with_qa("job", revision, &next, "audit", &[])
        .await
        .unwrap();
    assert_eq!(repo.qa_issues("job").await.unwrap(), vec![saved[0].clone()]);
}

#[tokio::test]
async fn uploads_are_deduplicated_by_episode_chat_and_size() {
    let repo = Repository::in_memory().await.unwrap();
    let entry = episode();
    repo.upsert_episode(&entry).await.unwrap();
    assert!(
        repo.record_upload(&entry.id, -100, 5, "telegram-file", 8192)
            .await
            .unwrap()
    );
    assert!(
        !repo
            .record_upload(&entry.id, -100, 6, "duplicate", 8192)
            .await
            .unwrap()
    );
    assert!(
        repo.record_upload(&entry.id, -200, 5, "different-chat", 8192)
            .await
            .unwrap()
    );
    assert!(
        repo.record_upload(&entry.id, -100, 7, "different-size", 4096)
            .await
            .unwrap()
    );
    assert!(
        repo.record_upload(&entry.id, -100, 5, "conflicting-message", 4096 * 3)
            .await
            .is_err()
    );
    let upload = repo
        .find_upload(&entry.id, -100, 8192)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(upload.message_id, 5);
    assert_eq!(upload.file_id, "telegram-file");
    assert!(
        repo.find_upload(&entry.id, -100, 1024)
            .await
            .unwrap()
            .is_none()
    );
}
