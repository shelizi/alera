-- Dedicated private PostgreSQL schema, deliberately separate from hosted migrations.
CREATE TABLE private_store_guard (id INTEGER PRIMARY KEY CHECK(id=1));
INSERT INTO private_store_guard(id) VALUES(1);
CREATE TABLE accounts (
    id TEXT PRIMARY KEY NOT NULL,
    primary_email TEXT NOT NULL,
    created_at BIGINT NOT NULL,
    revoked_at BIGINT
);

CREATE TABLE account_identities (
    provider TEXT NOT NULL CHECK (provider IN ('google','github')),
    provider_user_id TEXT NOT NULL,
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    email TEXT,
    email_verified BOOLEAN NOT NULL DEFAULT FALSE,
    PRIMARY KEY(provider,provider_user_id)
);

CREATE TABLE relay_devices (
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('runtime','mobile')),
    id TEXT NOT NULL CHECK(length(id) BETWEEN 1 AND 128 AND id <> '~mcp'),
    name TEXT NOT NULL,
    public_key BYTEA,
    key_version INTEGER,
    created_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL,
    revoked_at BIGINT,
    relay_enabled BOOLEAN NOT NULL DEFAULT FALSE,
    mcp_access TEXT NOT NULL DEFAULT 'off' CHECK(mcp_access IN ('off','read','full')),
    CHECK((public_key IS NULL AND key_version IS NULL) OR
          (public_key IS NOT NULL AND octet_length(public_key)=32 AND key_version IS NOT NULL AND key_version BETWEEN 1 AND 1000000)),
    CHECK(public_key IS NOT NULL OR NOT relay_enabled),
    CHECK(relay_enabled OR mcp_access='off'),
    CHECK(revoked_at IS NULL OR NOT relay_enabled),
    CHECK(kind='runtime' OR mcp_access='off'),
    PRIMARY KEY(account_id,kind,id)
);
CREATE UNIQUE INDEX runtime_owner ON relay_devices(id) WHERE kind='runtime';
CREATE TABLE relay_used_grants (
    jti TEXT PRIMARY KEY NOT NULL,
    expires_at BIGINT NOT NULL
);
CREATE INDEX relay_used_expiry ON relay_used_grants(expires_at);
CREATE TABLE auth_transactions (
    id TEXT PRIMARY KEY NOT NULL,
    state_hash BYTEA NOT NULL CHECK(octet_length(state_hash)=32),
    provider TEXT NOT NULL CHECK(provider IN ('google','github')),
    redirect_uri TEXT NOT NULL,
    code_challenge TEXT NOT NULL,
    nonce TEXT,
    client_id TEXT NOT NULL CHECK(length(client_id) BETWEEN 1 AND 128 AND client_id <> '~mcp'),
    client_kind TEXT NOT NULL CHECK(client_kind IN ('runtime','mobile')),
    device_name TEXT NOT NULL,
    created_at BIGINT NOT NULL,
    expires_at BIGINT NOT NULL,
    used_at BIGINT,
    CHECK(expires_at>created_at),
    CHECK(provider <> 'google' OR nonce IS NOT NULL)
);
CREATE INDEX auth_transactions_expiry ON auth_transactions(expires_at);

CREATE TABLE refresh_token_families (
    id TEXT PRIMARY KEY NOT NULL,
    account_id TEXT NOT NULL,
    client_kind TEXT NOT NULL CHECK(client_kind IN ('runtime','mobile')),
    client_id TEXT NOT NULL,
    authenticated_at BIGINT NOT NULL,
    created_at BIGINT NOT NULL,
    last_used_at BIGINT NOT NULL,
    absolute_expires_at BIGINT NOT NULL,
    revoked_at BIGINT,
    revoke_reason TEXT,
    FOREIGN KEY(account_id,client_kind,client_id)
        REFERENCES relay_devices(account_id,kind,id) ON DELETE CASCADE,
    CHECK(absolute_expires_at>created_at)
);
CREATE INDEX refresh_family_device ON refresh_token_families(account_id,client_kind,client_id);
CREATE INDEX refresh_family_expiry ON refresh_token_families(absolute_expires_at);

CREATE TABLE refresh_tokens (
    id TEXT PRIMARY KEY NOT NULL,
    family_id TEXT NOT NULL REFERENCES refresh_token_families(id) ON DELETE CASCADE,
    token_hash BYTEA NOT NULL UNIQUE CHECK(octet_length(token_hash)=32),
    issued_at BIGINT NOT NULL,
    inactivity_expires_at BIGINT NOT NULL,
    used_at BIGINT,
    replaced_by_id TEXT REFERENCES refresh_tokens(id) ON DELETE SET NULL,
    CHECK(inactivity_expires_at>issued_at)
);
CREATE UNIQUE INDEX refresh_one_active_token ON refresh_tokens(family_id) WHERE used_at IS NULL;
CREATE INDEX refresh_token_family ON refresh_tokens(family_id);
-- Private API issued leases are bound to the owning login session.
-- Store credential IDs, never the signed token.
CREATE TABLE relay_issued_grants (
    jti TEXT PRIMARY KEY NOT NULL,
    family_id TEXT NOT NULL REFERENCES refresh_token_families(id) ON DELETE CASCADE,
    runtime_id TEXT NOT NULL,
    expires_at BIGINT NOT NULL
);
CREATE INDEX relay_issued_expiry ON relay_issued_grants(expires_at);
CREATE INDEX relay_issued_family ON relay_issued_grants(family_id);

-- Mobile pairing: one-use code tied to the issuing runtime login and key.
CREATE TABLE mobile_enrollments (
    code_hash BYTEA PRIMARY KEY NOT NULL CHECK(octet_length(code_hash)=32),
    family_id TEXT NOT NULL REFERENCES refresh_token_families(id) ON DELETE CASCADE,
    runtime_id TEXT NOT NULL,
    runtime_key_version INTEGER NOT NULL CHECK(runtime_key_version BETWEEN 1 AND 1000000),
    device_id TEXT NOT NULL CHECK(length(device_id) BETWEEN 1 AND 128 AND device_id <> '~mcp'),
    created_at BIGINT NOT NULL,
    expires_at BIGINT NOT NULL,
    redeemed_at BIGINT,
    CHECK(expires_at>created_at)
);
CREATE INDEX mobile_enrollments_expiry ON mobile_enrollments(expires_at);
CREATE INDEX mobile_enrollments_family ON mobile_enrollments(family_id);

-- Keep batched retention and refresh-chain foreign-key cleanup indexed.
CREATE INDEX refresh_family_retired ON refresh_token_families(revoked_at) WHERE revoked_at IS NOT NULL;
CREATE INDEX refresh_token_replacement ON refresh_tokens(replaced_by_id);

-- Separate private credentials from verified OAuth identities.
CREATE TABLE local_credentials (
    account_id TEXT PRIMARY KEY NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    login TEXT NOT NULL UNIQUE CHECK(length(login) BETWEEN 3 AND 320),
    salt BYTEA NOT NULL CHECK(octet_length(salt)=32),
    password_hash BYTEA NOT NULL CHECK(octet_length(password_hash)=32),
    iterations INTEGER NOT NULL CHECK(iterations=600000),
    created_at BIGINT NOT NULL
);

-- Private SQLite configuration storage, isolated by authenticated account.
CREATE TABLE configuration_revisions (
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    revision BIGINT NOT NULL CHECK(revision > 0),
    operation_id TEXT NOT NULL,
    request_hash TEXT NOT NULL CHECK(length(request_hash)=64),
    document TEXT NOT NULL CHECK(octet_length(document) <= 524288),
    device_name TEXT NOT NULL,
    client_id TEXT NOT NULL,
    summary TEXT NOT NULL,
    created_at BIGINT NOT NULL,
    PRIMARY KEY(account_id,revision),
    UNIQUE(account_id,operation_id)
);

CREATE TABLE configuration_request_limits (
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    operation TEXT NOT NULL CHECK(operation IN ('read','write')),
    window_started_at BIGINT NOT NULL,
    request_count BIGINT NOT NULL CHECK(request_count > 0),
    PRIMARY KEY(account_id,operation)
);
