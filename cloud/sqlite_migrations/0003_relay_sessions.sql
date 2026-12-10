-- Private API issued leases are bound to the owning login session.
-- Store credential IDs, never the signed token.
CREATE TABLE relay_issued_grants (
    jti TEXT PRIMARY KEY NOT NULL,
    family_id TEXT NOT NULL REFERENCES refresh_token_families(id) ON DELETE CASCADE,
    runtime_id TEXT NOT NULL,
    expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX relay_issued_expiry ON relay_issued_grants(expires_at);
CREATE INDEX relay_issued_family ON relay_issued_grants(family_id);
