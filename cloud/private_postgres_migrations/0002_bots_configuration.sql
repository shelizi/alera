-- The synchronized Bots of an account: a document of its own, so clients that
-- know only configuration_revisions keep reading and writing theirs.
CREATE TABLE bots_configuration_revisions (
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
