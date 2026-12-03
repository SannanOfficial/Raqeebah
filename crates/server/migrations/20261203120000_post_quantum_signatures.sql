-- A second signature on every checkpoint, made with ML-DSA-65 (FIPS 204).
--
-- Ed25519 rests on the elliptic-curve discrete logarithm, which a large quantum
-- computer solves. A checkpoint signature is evidence that has to hold for as
-- long as the register is kept, so it cannot wait for that to become practical:
-- whoever could forge one could rewrite a chain and re-sign it, and the forgery
-- would verify. The two signatures are over the same chain head and both must
-- verify, so the pair is at least as strong as the stronger of them.
--
-- BYTEA rather than hex TEXT like its neighbour: this signature is 3,309 bytes,
-- and doubling it for readability would be paid on every checkpoint.
--
-- Nullable only because rows written before this migration have none. The
-- server countersigns those once, on its first start against this schema, and
-- from then on verification reports a row without one as a finding.
ALTER TABLE chain_signatures
    ADD COLUMN pq_signature      BYTEA,
    ADD COLUMN pq_public_key_id  TEXT,
    ADD CONSTRAINT chain_signatures_pq_pair
        CHECK ((pq_signature IS NULL) = (pq_public_key_id IS NULL));

ALTER TABLE audit_signatures
    ADD COLUMN pq_signature      BYTEA,
    ADD COLUMN pq_public_key_id  TEXT,
    ADD CONSTRAINT audit_signatures_pq_pair
        CHECK ((pq_signature IS NULL) = (pq_public_key_id IS NULL));
