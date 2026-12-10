-- Login registration and relay approval are separate. A signed-in device
-- may exist without an E2E key, but cannot obtain a relay connection.
ALTER TABLE relay_devices RENAME TO relay_devices_v1;
DROP INDEX runtime_owner;
CREATE TABLE relay_devices (
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('runtime','mobile')),
    id TEXT NOT NULL CHECK(length(id) BETWEEN 1 AND 128 AND id <> '~mcp'),
    name TEXT NOT NULL,
    public_key BLOB,
    key_version INTEGER,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    revoked_at INTEGER,
    relay_enabled INTEGER NOT NULL DEFAULT 0 CHECK(relay_enabled IN (0,1)),
    mcp_access TEXT NOT NULL DEFAULT 'off' CHECK(mcp_access IN ('off','read','full')),
    CHECK((public_key IS NULL AND key_version IS NULL) OR
          (public_key IS NOT NULL AND length(public_key)=32 AND key_version IS NOT NULL AND key_version BETWEEN 1 AND 1000000)),
    CHECK(public_key IS NOT NULL OR relay_enabled=0),
    CHECK(relay_enabled=1 OR mcp_access='off'),
    CHECK(revoked_at IS NULL OR relay_enabled=0),
    CHECK(kind='runtime' OR mcp_access='off'),
    PRIMARY KEY(account_id,kind,id)
) STRICT;
INSERT INTO relay_devices SELECT account_id,kind,id,name,public_key,key_version,created_at,updated_at,revoked_at,relay_enabled,mcp_access FROM relay_devices_v1;
DROP TABLE relay_devices_v1;
CREATE UNIQUE INDEX runtime_owner ON relay_devices(id) WHERE kind='runtime';

ALTER TABLE account_identities ADD COLUMN email TEXT;
ALTER TABLE account_identities ADD COLUMN email_verified INTEGER NOT NULL DEFAULT 0 CHECK(email_verified IN (0,1));

CREATE TABLE auth_transactions (
    id TEXT PRIMARY KEY NOT NULL,
    state_hash BLOB NOT NULL CHECK(length(state_hash)=32),
    provider TEXT NOT NULL CHECK(provider IN ('google','github')),
    redirect_uri TEXT NOT NULL,
    code_challenge TEXT NOT NULL,
    nonce TEXT,
    client_id TEXT NOT NULL CHECK(length(client_id) BETWEEN 1 AND 128 AND client_id <> '~mcp'),
    client_kind TEXT NOT NULL CHECK(client_kind IN ('runtime','mobile')),
    device_name TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    used_at INTEGER,
    CHECK(expires_at>created_at),
    CHECK(provider <> 'google' OR nonce IS NOT NULL)
) STRICT;
CREATE INDEX auth_transactions_expiry ON auth_transactions(expires_at);

CREATE TABLE refresh_token_families (
    id TEXT PRIMARY KEY NOT NULL,
    account_id TEXT NOT NULL,
    client_kind TEXT NOT NULL CHECK(client_kind IN ('runtime','mobile')),
    client_id TEXT NOT NULL,
    authenticated_at INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    last_used_at INTEGER NOT NULL,
    absolute_expires_at INTEGER NOT NULL,
    revoked_at INTEGER,
    revoke_reason TEXT,
    FOREIGN KEY(account_id,client_kind,client_id)
        REFERENCES relay_devices(account_id,kind,id) ON DELETE CASCADE,
    CHECK(absolute_expires_at>created_at)
) STRICT;
CREATE INDEX refresh_family_device ON refresh_token_families(account_id,client_kind,client_id);
CREATE INDEX refresh_family_expiry ON refresh_token_families(absolute_expires_at);

CREATE TABLE refresh_tokens (
    id TEXT PRIMARY KEY NOT NULL,
    family_id TEXT NOT NULL REFERENCES refresh_token_families(id) ON DELETE CASCADE,
    token_hash BLOB NOT NULL UNIQUE CHECK(length(token_hash)=32),
    issued_at INTEGER NOT NULL,
    inactivity_expires_at INTEGER NOT NULL,
    used_at INTEGER,
    replaced_by_id TEXT REFERENCES refresh_tokens(id) ON DELETE SET NULL,
    CHECK(inactivity_expires_at>issued_at)
) STRICT;
CREATE UNIQUE INDEX refresh_one_active_token ON refresh_tokens(family_id) WHERE used_at IS NULL;
CREATE INDEX refresh_token_family ON refresh_tokens(family_id);
