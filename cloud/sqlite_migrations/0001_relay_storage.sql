-- Private cloud schema; independent of the hosted PostgreSQL migrations.
CREATE TABLE accounts (
    id TEXT PRIMARY KEY NOT NULL,
    primary_email TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    revoked_at INTEGER
) STRICT;

CREATE TABLE account_identities (
    provider TEXT NOT NULL CHECK (provider IN ('google','github')),
    provider_user_id TEXT NOT NULL,
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    PRIMARY KEY(provider,provider_user_id)
) STRICT;

-- Both runtime and mobile identities have a single ownership/key record.
-- Enrollment is a trusted operation, not automatic on receipt of a JWT.
CREATE TABLE relay_devices (
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('runtime','mobile')),
    id TEXT NOT NULL CHECK(length(id) BETWEEN 1 AND 128 AND id <> '~mcp'),
    name TEXT NOT NULL,
    public_key BLOB NOT NULL CHECK(length(public_key)=32),
    key_version INTEGER NOT NULL CHECK(key_version BETWEEN 1 AND 1000000),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    revoked_at INTEGER,
    relay_enabled INTEGER NOT NULL DEFAULT 0 CHECK(relay_enabled IN (0,1)),
    mcp_access TEXT NOT NULL DEFAULT 'off' CHECK(mcp_access IN ('off','read','full')),
    CHECK(kind='runtime' OR mcp_access='off'),
    PRIMARY KEY(account_id,kind,id)
) STRICT;
CREATE UNIQUE INDEX runtime_owner ON relay_devices(id) WHERE kind='runtime';

-- Only credential IDs and expiry are retained; never tokens or payloads.
CREATE TABLE relay_used_grants (
    jti TEXT PRIMARY KEY NOT NULL,
    expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX relay_used_expiry ON relay_used_grants(expires_at);
