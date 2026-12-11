-- Private SQLite configuration storage, isolated by authenticated account.
CREATE TABLE configuration_revisions (
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    revision INTEGER NOT NULL CHECK(revision > 0),
    operation_id TEXT NOT NULL,
    request_hash TEXT NOT NULL CHECK(length(request_hash)=64),
    document TEXT NOT NULL CHECK(length(CAST(document AS BLOB)) <= 524288),
    device_name TEXT NOT NULL,
    client_id TEXT NOT NULL,
    summary TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY(account_id,revision),
    UNIQUE(account_id,operation_id)
) STRICT;

CREATE TABLE configuration_request_limits (
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    operation TEXT NOT NULL CHECK(operation IN ('read','write')),
    window_started_at INTEGER NOT NULL,
    request_count INTEGER NOT NULL CHECK(request_count > 0),
    PRIMARY KEY(account_id,operation)
) STRICT;
