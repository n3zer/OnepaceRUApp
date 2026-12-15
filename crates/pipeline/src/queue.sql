CREATE TABLE IF NOT EXISTS pipeline_queue (
    job_id TEXT PRIMARY KEY NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    studio TEXT NOT NULL,
    priority INTEGER NOT NULL,
    stage INTEGER NOT NULL CHECK (stage BETWEEN 0 AND 6),
    state TEXT NOT NULL CHECK (state IN ('Queued', 'Paused', 'Cancelled', 'Finished')),
    active INTEGER NOT NULL DEFAULT 0 CHECK (active IN (0, 1))
) STRICT;

CREATE TABLE IF NOT EXISTS pipeline_recovery (
    job_id TEXT PRIMARY KEY NOT NULL REFERENCES pipeline_queue(job_id) ON DELETE CASCADE,
    last_completed INTEGER CHECK (last_completed BETWEEN 0 AND 6),
    audio_only INTEGER NOT NULL DEFAULT 0 CHECK (audio_only IN (0, 1)),
    pending_manifest TEXT
) STRICT;
