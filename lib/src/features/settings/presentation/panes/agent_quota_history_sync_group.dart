part of 'agent_quota_settings_group.dart';

class const _HistorySyncGroup({
  required final String hostId,
  required final AgentQuotaHostSettings settings,
  required final SettingsController controller,
  required final String query,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final sync = settings.historySync;
    return AleraSettingsGroup(
      title: 'Agent History Sync',
      description: 'Keep account logins separate. Share native conversation history only between accounts of the same Agent on this host.',
      children: <Widget>[
        AleraDisclosureRow(
          title: 'History Sharing Mode',
          summary: context.tr(_modeLabel(sync.mode)),
          expand: quotaSettingsSearchMatches(context, query, const <String>[
            'History Sharing Mode',
            'Agent History Sync',
          ]),
          children: <Widget>[
            AleraSettingRow(
              title: 'History Sharing Mode',
              description: 'Accounts remain separate by default. Choose Sync All or Sync by Group to explicitly share history with other accounts of the same Agent.',
              controlWidth: 340,
              child: DropdownButton<AgentHistorySyncMode>(
                isExpanded: true,
                value: sync.mode,
                items: <DropdownMenuItem<AgentHistorySyncMode>>[
                  for (final mode in AgentHistorySyncMode.values)
                    DropdownMenuItem(
                      value: mode,
                      child: Text(context.tr(_modeLabel(mode))),
                    ),
                ],
                onChanged: (mode) {
                  if (mode == null) return;
                  unawaited(
                    controller.setAgentHistorySyncMode(
                      hostId: hostId,
                      mode: mode,
                    ),
                  );
                },
              ),
            ),
            if (sync.mode == AgentHistorySyncMode.groups) ...<Widget>[
              for (final (provider, accountId, label) in _accounts())
                _historySyncGroupRow(
                  hostId: hostId,
                  provider: provider,
                  accountId: accountId,
                  label: label,
                  sync: sync,
                  controller: controller,
                ),
              Padding(
                padding: const EdgeInsets.all(AleraTokens.space16),
                child: Text(
                  context.tr(
                    'Enter the same group name for accounts that should sync. '
                    'An empty group remains isolated. Group names do not mix Codex, Claude or AGY formats. '
                    'Antigravity history mirroring is not supported yet.',
                  ),
                ),
              ),
            ],
            Padding(
              padding: const EdgeInsets.all(AleraTokens.space16),
              child: Text(
                context.tr(
                  'History only: credentials, configuration, active session files, '
                  'and authentication tokens are never shared. Changing to Separate '
                  'does not delete history already copied.',
                ),
              ),
            ),
          ],
        ),
      ],
    );
  }

  static String _modeLabel(AgentHistorySyncMode mode) => switch (mode) {
    AgentHistorySyncMode.separate => 'Keep Separate (Default)',
    AgentHistorySyncMode.all => 'Sync All (Opt-in)',
    AgentHistorySyncMode.groups => 'Sync by Group (Opt-in)',
  };

  List<(String, String, String)> _accounts() => <(String, String, String)>[
    ('codex', 'default', 'Codex Default'),
    for (final profile in settings.codexProfiles)
      ('codex', profile.profile, 'Codex · ${profile.alias}'),
    ('claude', 'default', 'Claude Default'),
    for (final profile in settings.claudeProfiles)
      ('claude', profile.profile, 'Claude · ${profile.alias}'),
    ('agy', 'default', 'Antigravity Default'),
    for (final profile in settings.agyProfiles)
      (
        'agy',
        profile.accountId,
        'Antigravity · ${profile.alias} (not supported)',
      ),
  ];
}

Widget _historySyncGroupRow({
  required String hostId,
  required String provider,
  required String accountId,
  required String label,
  required AgentHistorySyncSettings sync,
  required SettingsController controller,
}) {
  return SettingsTextRow(
    key: ValueKey<String>('history-sync-group-$provider:$accountId'),
    title: label,
    description: accountId,
    value: sync.accountGroups['$provider:$accountId'] ?? '',
    hintText: 'e.g. work',
    onChanged: (value) {
      unawaited(
        controller.setAgentHistorySyncAccountGroup(
          hostId: hostId,
          provider: provider,
          accountId: accountId,
          group: value,
        ),
      );
    },
  );
}
