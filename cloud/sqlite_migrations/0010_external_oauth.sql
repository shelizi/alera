-- OAuth for external agents. Only hashes of secrets, codes and tokens are kept.
CREATE TABLE external_oauth_clients (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    secret_hash BLOB NOT NULL CHECK(length(secret_hash)=32),
    redirect_uris TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    revoked_at INTEGER
) STRICT;

-- One authorization request waiting for its owner. Deleted when answered.
CREATE TABLE external_oauth_requests (
    ticket_hash BLOB PRIMARY KEY NOT NULL,
    browser_hash BLOB NOT NULL,
    csrf_hash BLOB NOT NULL,
    client_id TEXT NOT NULL REFERENCES external_oauth_clients(id) ON DELETE CASCADE,
    redirect_uri TEXT NOT NULL,
    client_state TEXT,
    code_challenge TEXT NOT NULL,
    write_requested INTEGER NOT NULL,
    account_id TEXT REFERENCES accounts(id) ON DELETE CASCADE,
    provider TEXT,
    provider_nonce TEXT,
    created_at INTEGER NOT NULL,
    expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX external_oauth_request_expiry ON external_oauth_requests(expires_at);

CREATE TABLE external_oauth_grants (
    id TEXT PRIMARY KEY NOT NULL,
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    client_id TEXT NOT NULL REFERENCES external_oauth_clients(id) ON DELETE CASCADE,
    runtime_id TEXT NOT NULL,
    can_write INTEGER NOT NULL,
    created_at INTEGER NOT NULL,
    last_used_at INTEGER NOT NULL,
    absolute_expires_at INTEGER NOT NULL,
    revoked_at INTEGER,
    revoke_reason TEXT,
    notified_at INTEGER
) STRICT;
CREATE INDEX external_oauth_grant_account ON external_oauth_grants(account_id);
CREATE INDEX external_oauth_grant_client ON external_oauth_grants(client_id);

CREATE TABLE external_oauth_codes (
    code_hash BLOB PRIMARY KEY NOT NULL,
    client_id TEXT NOT NULL REFERENCES external_oauth_clients(id) ON DELETE CASCADE,
    redirect_uri TEXT NOT NULL,
    code_challenge TEXT NOT NULL,
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    runtime_id TEXT NOT NULL,
    can_write INTEGER NOT NULL,
    expires_at INTEGER NOT NULL,
    used_at INTEGER,
    grant_id TEXT REFERENCES external_oauth_grants(id) ON DELETE SET NULL
) STRICT;
CREATE INDEX external_oauth_code_expiry ON external_oauth_codes(expires_at);

CREATE TABLE external_oauth_refresh_tokens (
    token_hash BLOB PRIMARY KEY NOT NULL,
    grant_id TEXT NOT NULL REFERENCES external_oauth_grants(id) ON DELETE CASCADE,
    issued_at INTEGER NOT NULL,
    inactivity_expires_at INTEGER NOT NULL,
    used_at INTEGER
) STRICT;
CREATE INDEX external_oauth_refresh_grant ON external_oauth_refresh_tokens(grant_id);
