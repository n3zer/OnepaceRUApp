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
async fn chronology_migration_backfills_original_numbers_for_existing_episodes() {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql(include_str!("../migrations/0001_initial.sql"))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(
        "INSERT INTO episodes (id, arc, episode_number, title) VALUES
             ('first', 'Z Arc', 1, 'First'),
             ('second', 'Z Arc', 2, 'Second'),
             ('third', 'A Arc', 1, 'Third');
         INSERT INTO episode_original_numbers VALUES
             ('first', 320), ('second', 2), ('third', 6);",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::raw_sql(include_str!(
        "../migrations/0002_episode_chronology_and_progress.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::raw_sql("UPDATE episodes SET arc_order = 0 WHERE arc = 'A Arc'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(include_str!("../migrations/0003_episode_arc_order_fallback.sql"))
        .execute(&pool)
        .await
        .unwrap();
    let repo = Repository { pool };
    let episodes = repo.list_episodes_with_progress().await.unwrap();
    assert_eq!(repo.list_arcs().await.unwrap(), ["Z Arc", "A Arc"]);
    assert_eq!(
        episodes
            .iter()
            .map(|episode| (
                episode.id.as_str(),
                episode.earliest_original_episode_number,
            ))
            .collect::<Vec<_>>(),
        [
            ("first", Some(320)),
            ("second", Some(2)),
            ("third", Some(6))
        ]
    );
    assert!(
        episodes
            .iter()
            .all(|episode| !episode.is_watched && episode.watched_at.is_none())
    );
}

#[tokio::test]
async fn episode_progress_survives_catalog_updates_and_jobs_follow_story_order() {
    let repo = queued_job().await;
    let first = episode();
    let mut earlier = EpisodeCatalogEntry {
        id: "earlier".into(),
        arc: "Z Arc".into(),
        arc_order: 1,
        episode_number: 2,
        title: "Earlier episode".into(),
        original_episode_numbers: vec![8, 2],
        earliest_original_episode_number: Some(2),
        is_watched: false,
        watched_at: None,
    };
    let later = EpisodeCatalogEntry {
        id: first.id.clone(),
        arc: first.arc.clone(),
        arc_order: 2,
        episode_number: 1,
        title: first.title.clone(),
        original_episode_numbers: first.original_episode_numbers.clone(),
        earliest_original_episode_number: Some(1),
        is_watched: false,
        watched_at: None,
    };
    repo.upsert_catalog_episode(&later).await.unwrap();
    repo.upsert_catalog_episode(&earlier).await.unwrap();
    repo.enqueue_job(
        "earlier-job",
        "batch",
        &earlier.id,
        "fetch",
        "manifest.json",
    )
    .await
    .unwrap();
    assert_eq!(repo.list_arcs().await.unwrap(), ["Z Arc", "Romance Dawn"]);
    assert_eq!(
        repo.jobs_in_batch("batch").await.unwrap()[0].id,
        "earlier-job"
    );
    assert_eq!(
        repo.episodes_for_original(2).await.unwrap()[0].id,
        earlier.id
    );

    repo.set_episode_watched(&earlier.id, true).await.unwrap();
    let watched = repo.list_episodes_with_progress().await.unwrap().remove(0);
    assert_eq!(watched.id, earlier.id);
    assert_eq!(watched.earliest_original_episode_number, Some(2));
    assert!(watched.is_watched && watched.watched_at.is_some());

    earlier.title = "Updated episode".into();
    repo.upsert_catalog_episode(&earlier).await.unwrap();
    repo.set_episode_watched(&earlier.id, true).await.unwrap();
    let updated = repo.list_episodes_with_progress().await.unwrap().remove(0);
    assert_eq!(updated.title, earlier.title);
    assert_eq!(updated.watched_at, watched.watched_at);

    repo.set_episode_watched(&earlier.id, false).await.unwrap();
    let unwatched = repo.list_episodes_with_progress().await.unwrap().remove(0);
    assert!(!unwatched.is_watched);
    assert_eq!(unwatched.watched_at, None);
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
