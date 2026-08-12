ALTER TABLE event_rollups
    ADD COLUMN lag_ms_sum BIGINT NOT NULL DEFAULT 0,
    ADD COLUMN lag_ms_min BIGINT,
    ADD COLUMN lag_ms_max BIGINT;

WITH per_event AS (
    SELECT
        e.service_id,
        e.status,
        date_trunc('hour', e.timestamp  AT TIME ZONE 'UTC') AT TIME ZONE 'UTC' AS sender_bucket,
        date_trunc('hour', e.created_at AT TIME ZONE 'UTC') AT TIME ZONE 'UTC' AS received_bucket,
        GREATEST(
            -86400000,
            LEAST(86400000,
                  (EXTRACT(EPOCH FROM (e.created_at - e.timestamp)) * 1000)::bigint)
        ) AS lag_ms
      FROM events e
),
sender AS (
    SELECT service_id, sender_bucket AS bucket_hour, status, 'sender' AS bucket_source,
           sum(lag_ms)::bigint AS s, min(lag_ms) AS lo, max(lag_ms) AS hi
      FROM per_event GROUP BY 1, 2, 3
),
received AS (
    SELECT service_id, received_bucket AS bucket_hour, status, 'received' AS bucket_source,
           sum(lag_ms)::bigint AS s, min(lag_ms) AS lo, max(lag_ms) AS hi
      FROM per_event GROUP BY 1, 2, 3
),
merged AS (SELECT * FROM sender UNION ALL SELECT * FROM received)
UPDATE event_rollups r
   SET lag_ms_sum = b.s,
       lag_ms_min = b.lo,
       lag_ms_max = b.hi
  FROM merged b
 WHERE r.service_id    = b.service_id
   AND r.bucket_hour   = b.bucket_hour
   AND r.status        = b.status
   AND r.bucket_source = b.bucket_source;
