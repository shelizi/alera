-- Mobile pairing: one-use code tied to the issuing runtime login and key.
CREATE TABLE mobile_enrollments (
    code_hash BLOB PRIMARY KEY NOT NULL CHECK(length(code_hash)=32),
    family_id TEXT NOT NULL REFERENCES refresh_token_families(id) ON DELETE CASCADE,
    runtime_id TEXT NOT NULL,
    runtime_key_version INTEGER NOT NULL CHECK(runtime_key_version BETWEEN 1 AND 1000000),
    device_id TEXT NOT NULL CHECK(length(device_id) BETWEEN 1 AND 128 AND device_id <> '~mcp'),
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    redeemed_at INTEGER,
    CHECK(expires_at>created_at)
) STRICT;
CREATE INDEX mobile_enrollments_expiry ON mobile_enrollments(expires_at);
CREATE INDEX mobile_enrollments_family ON mobile_enrollments(family_id);
