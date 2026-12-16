DROP VIEW episode_chronology;

CREATE VIEW episode_chronology AS
SELECT e.*,
       COALESCE(MIN(NULLIF(arc_order, 0)) OVER (PARTITION BY arc), 2147483647)
           AS sort_arc_order,
       CASE WHEN arc = 'Local Override' THEN earliest_original_episode_number
            ELSE MIN(earliest_original_episode_number) OVER (PARTITION BY arc)
       END AS sort_arc_start
FROM episodes e;
