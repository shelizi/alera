/// How the end of an adapter probe is explained to people.
String managementAdapterExitLabel(Object? outcome) => switch (outcome) {
  'graceful' => 'normal exit',
  'exitedWithError' => 'nonzero exit',
  'forced' => 'forced termination',
  'forcedHostDeadline' => 'Host shutdown deadline',
  _ => 'cleanup unconfirmed',
};

/// The name people know a management Agent by.
String managementProviderName(Object? id) => switch (id) {
  'claude' => 'Claude Code',
  'codex' => 'Codex',
  'agy' => 'Antigravity',
  'devin' => 'Devin',
  'grok' => 'Grok',
  'pi' => 'Pi Agent',
  'vibe' => 'Mistral Vibe',
  _ => 'Choose Agent',
};
