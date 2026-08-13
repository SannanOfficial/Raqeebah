-- Redaction must also destroy an embedding that has not been written yet.
--
-- `tombstone_event` already deleted from `event_embeddings`, which covers an
-- event that was embedded before it was redacted. It did nothing about one
-- sitting in the embedding queue: the worker holds the message in memory across
-- the model call, so a tombstone landing in that window deleted nothing, and the
-- worker then wrote a vector of text that was already supposed to be gone.
--
-- The fix is an ordering, not an extra delete. The queue row is the token: the
-- worker removes it and writes the vector in one statement, so whoever takes the
-- row is responsible for the embedding. This function deletes the queue row
-- FIRST, which blocks until the worker's statement commits; the delete from
-- `event_embeddings` that follows then runs on a fresh snapshot and sees the
-- vector the worker just wrote. If the tombstone takes the row first, the worker
-- finds nothing to remove and writes nothing at all.
--
-- Putting the queue delete AFTER the embedding delete reopens the hole, because
-- the embedding delete would then run against a snapshot predating the worker's
-- commit. The order is a barrier, not housekeeping. Do not tidy it.
--
-- Both deletes are guarded on the table existing, because similarity search is
-- optional and redaction must never depend on it.
--
-- SECURITY DEFINER is respecified deliberately: CREATE OR REPLACE resets
-- unspecified attributes to their defaults, and losing it would break
-- tombstoning wherever the application role does not hold UPDATE on events —
-- which is the recommended hardened posture.
CREATE OR REPLACE FUNCTION tombstone_event(
    p_event_id         UUID,
    p_event_ts         TIMESTAMPTZ,
    p_actor_id         UUID,
    p_actor_email      TEXT,
    p_reason           TEXT,
    p_sequence_number  BIGINT,
    p_content_hash     TEXT,
    p_chain_hash       TEXT
) RETURNS VOID AS $$
BEGIN
    UPDATE events
       SET message = NULL,
           content_salt = NULL,
           search_vector = NULL
     WHERE id = p_event_id AND timestamp = p_event_ts;

    IF NOT FOUND THEN
        RAISE EXCEPTION 'event % not found', p_event_id;
    END IF;

    -- First: the barrier. See the note above.
    IF to_regclass('embedding_queue') IS NOT NULL THEN
        DELETE FROM embedding_queue
         WHERE event_id = p_event_id AND event_ts = p_event_ts;
    END IF;

    -- An embedding is derived from the message, so it dies with it — the same
    -- reason search_vector is nulled above.
    --
    -- This is not tidiness. The salt exists so a destroyed message cannot be
    -- confirmed against a guess; an intact embedding hands that capability
    -- straight back, since a guess can be embedded and compared by distance
    -- without the salt. Embedding inversion recovers a good deal of the
    -- original text besides.
    IF to_regclass('event_embeddings') IS NOT NULL THEN
        DELETE FROM event_embeddings
         WHERE event_id = p_event_id AND event_ts = p_event_ts;
    END IF;

    INSERT INTO tombstones (event_id, event_ts, actor_id, reason)
    VALUES (p_event_id, p_event_ts, p_actor_id, p_reason);

    INSERT INTO audit_log (
        sequence_number, user_id, actor_email, action, target_id,
        details, content_hash, chain_hash, timestamp
    )
    VALUES (
        p_sequence_number, p_actor_id, p_actor_email, 'tombstone_event',
        p_event_id::text, jsonb_build_object('reason', p_reason),
        p_content_hash, p_chain_hash, now()
    );
END;
$$ LANGUAGE plpgsql SECURITY DEFINER;
