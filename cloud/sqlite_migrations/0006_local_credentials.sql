-- Separate private credentials from verified OAuth identities.
CREATE TABLE local_credentials (
    account_id TEXT PRIMARY KEY NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    login TEXT NOT NULL UNIQUE CHECK(length(login) BETWEEN 3 AND 320),
    salt BLOB NOT NULL CHECK(length(salt)=32),
    password_hash BLOB NOT NULL CHECK(length(password_hash)=32),
    iterations INTEGER NOT NULL CHECK(iterations=600000),
    created_at INTEGER NOT NULL
) STRICT;
