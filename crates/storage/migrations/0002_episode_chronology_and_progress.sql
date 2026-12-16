ALTER TABLE episodes ADD COLUMN arc_order INTEGER NOT NULL DEFAULT 2147483647;
ALTER TABLE episodes ADD COLUMN earliest_original_episode_number INTEGER;
ALTER TABLE episodes ADD COLUMN is_watched INTEGER NOT NULL DEFAULT 0
    CHECK (is_watched IN (0, 1));
ALTER TABLE episodes ADD COLUMN watched_at TEXT;

UPDATE episodes
SET earliest_original_episode_number = (
    SELECT MIN(original_episode_number)
    FROM episode_original_numbers
    WHERE episode_id = episodes.id
);

CREATE INDEX episodes_chronology ON episodes (arc_order, episode_number);

CREATE VIEW episode_chronology AS
SELECT e.*,
       MIN(arc_order) OVER (PARTITION BY arc) AS sort_arc_order,
       CASE WHEN arc = 'Local Override' THEN earliest_original_episode_number
            ELSE MIN(earliest_original_episode_number) OVER (PARTITION BY arc)
       END AS sort_arc_start
FROM episodes e;
