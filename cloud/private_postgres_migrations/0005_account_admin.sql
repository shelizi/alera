-- Administrators manage the accounts of a private server. Nobody is one after
-- the upgrade: the operator names the first with the command line or Web Admin.
ALTER TABLE accounts ADD COLUMN is_admin BOOLEAN NOT NULL DEFAULT FALSE;
-- No foreign keys: an entry outlives the accounts it names.
CREATE TABLE account_admin_audit (
    id TEXT PRIMARY KEY NOT NULL,
    at BIGINT NOT NULL,
    actor_account_id TEXT,
    action TEXT NOT NULL CHECK (action IN ('grant_admin','revoke_admin','remove_account')),
    target_account_id TEXT NOT NULL,
    target_email TEXT NOT NULL
);
