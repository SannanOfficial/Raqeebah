-- audit_log.user_id was a foreign key with ON DELETE SET NULL. It is also the
-- first input to the entry's content hash, so deleting a user rewrote a hashed
-- column on every entry that user had ever written, and each one stopped
-- reproducing its own digest. Verification reported them as content tampering
-- and would have gone on doing so forever.
--
-- The column is a snapshot of who acted, not a live reference to a row that
-- may outlive them, so it should never have carried a constraint that could
-- change it. Nothing joins audit_log to users or filters by this column; the
-- verifier is its only reader.

ALTER TABLE audit_log DROP CONSTRAINT IF EXISTS audit_log_user_id_fkey;
