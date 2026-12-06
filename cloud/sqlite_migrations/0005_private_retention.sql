-- Keep batched retention and refresh-chain foreign-key cleanup indexed.
CREATE INDEX refresh_family_retired ON refresh_token_families(revoked_at) WHERE revoked_at IS NOT NULL;
CREATE INDEX refresh_token_replacement ON refresh_tokens(replaced_by_id);
