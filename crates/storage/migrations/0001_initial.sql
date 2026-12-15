CREATE TABLE episodes (
    id TEXT PRIMARY KEY NOT NULL,
    arc TEXT NOT NULL,
    episode_number INTEGER NOT NULL CHECK (episode_number > 0),
    title TEXT NOT NULL,
    UNIQUE (arc, episode_number)
) STRICT;

CREATE TABLE episode_original_numbers (
    episode_id TEXT NOT NULL REFERENCES episodes(id) ON DELETE CASCADE,
    original_episode_number INTEGER NOT NULL CHECK (original_episode_number > 0),
    PRIMARY KEY (episode_id, original_episode_number)
) STRICT;

CREATE INDEX episode_original_numbers_lookup
    ON episode_original_numbers (original_episode_number, episode_id);

CREATE TABLE jobs (
    id TEXT PRIMARY KEY NOT NULL,
    batch_id TEXT NOT NULL,
    episode_id TEXT NOT NULL REFERENCES episodes(id),
    status TEXT NOT NULL DEFAULT 'Pending'
        CHECK (status IN ('Pending', 'Running', 'WaitUserTrack', 'AutoApprove', 'NeedsReview', 'Failed')),
    stage TEXT NOT NULL,
    progress_pct REAL NOT NULL DEFAULT 0 CHECK (progress_pct BETWEEN 0 AND 100),
    manifest_path TEXT NOT NULL,
    error TEXT,
    revision INTEGER NOT NULL DEFAULT 0 CHECK (revision >= 0),
    created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

CREATE INDEX jobs_batch_queue ON jobs (batch_id, created_at);
CREATE INDEX jobs_episode ON jobs (episode_id);

CREATE TABLE qa_issues (
    id INTEGER PRIMARY KEY,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    stage TEXT NOT NULL,
    code TEXT NOT NULL,
    message TEXT NOT NULL,
    timestamp_ms INTEGER CHECK (timestamp_ms >= 0),
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

CREATE INDEX qa_issues_job_stage ON qa_issues (job_id, stage, id);

CREATE TABLE tg_uploads (
    episode_id TEXT NOT NULL REFERENCES episodes(id),
    chat_id INTEGER NOT NULL,
    message_id INTEGER NOT NULL,
    file_id TEXT NOT NULL,
    file_size_bytes INTEGER NOT NULL CHECK (file_size_bytes >= 0),
    uploaded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (episode_id, chat_id, file_size_bytes),
    UNIQUE (chat_id, message_id)
) STRICT;
