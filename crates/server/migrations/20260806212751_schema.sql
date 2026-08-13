CREATE TABLE projects (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name        TEXT NOT NULL UNIQUE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE users (
    id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    email          TEXT NOT NULL UNIQUE,
    password_hash  TEXT NOT NULL,
    role           TEXT NOT NULL
                   CHECK (role IN ('viewer', 'admin', 'superadmin')),
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE sessions (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    token_hash  TEXT NOT NULL UNIQUE,
    expires_at  TIMESTAMPTZ NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX sessions_user_id_idx    ON sessions (user_id);
CREATE INDEX sessions_expires_at_idx ON sessions (expires_at);

CREATE TABLE project_memberships (
    user_id     UUID NOT NULL REFERENCES users(id)    ON DELETE CASCADE,
    project_id  UUID NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (user_id, project_id)
);

CREATE INDEX project_memberships_project_id_idx ON project_memberships (project_id);

CREATE TABLE services (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    project_id    UUID NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    process_name  TEXT NOT NULL,
    api_key_hash  TEXT NOT NULL UNIQUE,
    revoked       BOOLEAN NOT NULL DEFAULT FALSE,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at    TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (project_id, process_name)
);

CREATE INDEX services_project_id_idx ON services (project_id);

-- Partitioned by month. Every UNIQUE / PRIMARY KEY must include the
-- partition key, which is why timestamp appears in all of them.
CREATE TABLE events (
    id               UUID NOT NULL DEFAULT gen_random_uuid(),
    idempotency_key  TEXT NOT NULL,
    service_id       UUID NOT NULL REFERENCES services(id) ON DELETE RESTRICT,
    run_id           TEXT NOT NULL,
    sequence_number  BIGINT NOT NULL,
    -- `finished` is the honest reading of a non-zero exit: the process ended,
    -- and nothing here knows whether that was a failure. grep exits 1 when it
    -- matches nothing; diff exits 1 when files differ. A wrapper that called
    -- either a failure would be lying.
    status           TEXT NOT NULL
                     CHECK (status IN ('init', 'success', 'failure', 'finished', 'log')),
    message          TEXT,
    content_salt     BYTEA,
    content_hash     TEXT NOT NULL,
    chain_hash       TEXT NOT NULL,
    line_count       INTEGER NOT NULL DEFAULT 1,
    metadata         JSONB NOT NULL DEFAULT '{}'::jsonb,
    search_vector    tsvector,
    timestamp        TIMESTAMPTZ NOT NULL,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (id, timestamp),
    UNIQUE (run_id, idempotency_key, timestamp),
    UNIQUE (service_id, sequence_number, timestamp)
) PARTITION BY RANGE (timestamp);

CREATE UNIQUE INDEX one_lifecycle_event_per_run
    ON events (run_id, status, timestamp)
    WHERE status <> 'log';

CREATE INDEX events_run_id_idx        ON events (run_id);
CREATE INDEX events_service_id_idx    ON events (service_id);
CREATE INDEX events_timestamp_idx     ON events (timestamp DESC);
-- Partitioning is keyed on the sender's timestamp, so a query ordered by
-- receipt time cannot prune partitions and must scan each one in range.
-- This index keeps that path an index scan per partition rather than a
-- sequential scan.
CREATE INDEX events_created_at_idx    ON events (created_at DESC);
CREATE INDEX events_metadata_idx      ON events USING GIN (metadata);
CREATE INDEX events_search_vector_idx ON events USING GIN (search_vector);
CREATE INDEX events_chain_idx         ON events (service_id, sequence_number);

CREATE OR REPLACE FUNCTION events_update_search_vector()
RETURNS trigger AS $$
BEGIN
    NEW.search_vector := to_tsvector('english', COALESCE(NEW.message, ''));
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER events_search_vector_trigger
    BEFORE INSERT OR UPDATE ON events
    FOR EACH ROW EXECUTE FUNCTION events_update_search_vector();

-- Safety valve so an out-of-range timestamp never fails an insert.
CREATE TABLE events_default PARTITION OF events DEFAULT;

CREATE TABLE chain_signatures (
    id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    service_id       UUID NOT NULL REFERENCES services(id) ON DELETE RESTRICT,
    sequence_number  BIGINT NOT NULL,
    chain_head       TEXT NOT NULL,
    signature        TEXT NOT NULL,
    public_key_id    TEXT NOT NULL,
    signed_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (service_id, sequence_number)
);

CREATE INDEX chain_signatures_service_idx ON chain_signatures (service_id, sequence_number DESC);

CREATE TABLE tombstones (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    event_id    UUID NOT NULL,
    event_ts    TIMESTAMPTZ NOT NULL,
    actor_id    UUID REFERENCES users(id) ON DELETE SET NULL,
    reason      TEXT,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    FOREIGN KEY (event_id, event_ts) REFERENCES events(id, timestamp) ON DELETE RESTRICT
);

CREATE INDEX tombstones_event_idx ON tombstones (event_id);

-- The audit log records who did what to the events, so it needs the same
-- tamper-evidence the events themselves have. Without it, a superadmin could
-- tombstone an event and delete the row recording that they did — the event
-- chain would show content missing, but not who removed it.
--
-- A single global chain rather than one per service: audit entries are
-- infrequent and unpartitioned, so there is no reason to split them.
--
-- user_id carries no foreign key, and must not. It is the first input to the
-- entry's content hash, so an ON DELETE action would rewrite a hashed column
-- and every entry the departed user ever wrote would stop reproducing its own
-- digest — the chain would report content tampering where a routine account
-- deletion happened. A referential action is run by the system, so it would
-- also bypass the REVOKE below: the one write to this table the append-only
-- hardening cannot stop.
--
-- The column is a snapshot of who acted, not a live reference to a row that
-- may outlive them, and actor_email is stored beside it to name them.
CREATE TABLE audit_log (
    id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    sequence_number  BIGINT NOT NULL UNIQUE,
    user_id          UUID,
    actor_email      TEXT,
    action           TEXT NOT NULL,
    target_id        TEXT NOT NULL,
    details          JSONB NOT NULL DEFAULT '{}'::jsonb,
    content_hash     TEXT NOT NULL,
    chain_hash       TEXT NOT NULL,
    timestamp        TIMESTAMPTZ NOT NULL,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX audit_log_user_id_idx   ON audit_log (user_id);
CREATE INDEX audit_log_timestamp_idx ON audit_log (timestamp DESC);
CREATE INDEX audit_log_action_idx    ON audit_log (action);

CREATE TABLE audit_signatures (
    id               UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    sequence_number  BIGINT NOT NULL UNIQUE,
    chain_head       TEXT NOT NULL,
    signature        TEXT NOT NULL,
    public_key_id    TEXT NOT NULL,
    signed_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX audit_signatures_sequence_idx ON audit_signatures (sequence_number DESC);

-- Analytics rollups, incremented during ingestion so charts never scan the
-- events table. Each event contributes two rows: one bucketed on the
-- sender's claimed time, one on arrival. Neither timestamp is authoritative,
-- so charts offer the same choice the event timeline does.
CREATE TABLE event_rollups (
    service_id     UUID NOT NULL REFERENCES services(id) ON DELETE CASCADE,
    bucket_hour    TIMESTAMPTZ NOT NULL,
    status         TEXT NOT NULL,
    bucket_source  TEXT NOT NULL
                   CHECK (bucket_source IN ('sender', 'received')),
    event_count    BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (service_id, bucket_hour, status, bucket_source)
);

CREATE INDEX event_rollups_bucket_idx ON event_rollups (bucket_hour DESC);

-- Tombstoning wipes content and records the action atomically. The audit
-- entry's chain fields are computed by the caller and passed in, so the chain
-- logic lives in one place rather than being duplicated in SQL.
--
-- SECURITY DEFINER so the app role can call this without holding UPDATE on
-- events directly — the privilege exists but cannot be exercised as a bare
-- UPDATE, and the audit write cannot be skipped.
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
