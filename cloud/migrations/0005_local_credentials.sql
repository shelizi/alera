-- Operator-provisioned local credentials; not OAuth identities.
-- No public hosted registration or password-login route is enabled.
CREATE TABLE local_credentials (
    account_id UUID PRIMARY KEY REFERENCES accounts(id) ON DELETE CASCADE,
    login TEXT NOT NULL UNIQUE CHECK(length(login) BETWEEN 3 AND 320),
    salt BYTEA NOT NULL CHECK(octet_length(salt)=32),
    password_hash BYTEA NOT NULL CHECK(octet_length(password_hash)=32),
    iterations INTEGER NOT NULL CHECK(iterations=600000),
    created_at TIMESTAMPTZ NOT NULL
);
