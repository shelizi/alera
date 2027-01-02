part of 'agent_quota_settings_group.dart';

/// One line for each provider. Its accounts and variables open below it.
class const _ProviderRows({
  required final BuildContext context,
  required final String hostId,
  required final AgentQuotaHostSettings settings,
  required final SettingsController controller,
  required final Map<String, bool> environment,
  required final List<AgentQuotaSnapshot> snapshots,
  required final bool loading,
  required final String query,
}) {
  Widget build(AgentQuotaProviderId provider) {
    final enabled = settings.enabledProviders.contains(provider);
    final summary = quotaProviderSummary(
      words: context.aleraLocalizations,
      enabled: enabled,
      loading: loading,
      accounts: quotaProviderAccountCount(settings, provider),
      snapshots: <AgentQuotaSnapshot>[
        for (final snapshot in snapshots)
          if (snapshot.provider == provider) snapshot,
      ],
      credential: switch (_requiredVariable(provider)) {
        final String name => environment[name],
        null => null,
      },
      needsCredential: _requiredVariable(provider) != null,
    );
    return AleraDisclosureRow(
      key: ValueKey<String>('quota-provider-${provider.name}'),
      title: provider.label,
      summary: summary.text,
      needsAttention: summary.needsAttention,
      expand: quotaSettingsSearchMatches(
        context,
        query,
        _searchTerms(provider),
      ),
      leading: AgentQuotaProviderIcon(
        provider: provider,
        size: 16,
        showTooltip: false,
      ),
      trailing: <Widget>[
        // Claude is pinned per account, inside its row.
        if (provider != AgentQuotaProviderId.claude)
          _QuotaPinButton(
            pinned: settings.isQuotaPinned(provider),
            enabled: enabled,
            onChanged: (pinned) => _setPinned(
              AgentQuotaHostSettings.quotaPinKey(provider),
              pinned,
            ),
          ),
        Semantics(
          label: '${provider.label} ${context.tr('Quotas')}',
          child: Switch(
            value: enabled,
            onChanged: (value) => unawaited(
              controller.setAgentQuotaProviderEnabled(
                hostId: hostId,
                provider: provider,
                value: value,
              ),
            ),
          ),
        ),
      ],
      children: <Widget>[
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space16),
          child: Text(
            context.tr(_providerDescription(provider)),
            style: Theme.of(context).textTheme.bodySmall
                ?.copyWith(color: AleraTokens.foregroundMuted),
          ),
        ),
        ...switch (provider) {
          AgentQuotaProviderId.claude => _claude(),
          AgentQuotaProviderId.codex => _codex(),
          AgentQuotaProviderId.agy => _agy(),
          AgentQuotaProviderId.kimi => _kimi(),
          AgentQuotaProviderId.zai => _zai(),
          AgentQuotaProviderId.minimax => _minimax(),
          _ => const <Widget>[],
        },
        const SizedBox(height: AleraTokens.space8),
      ],
    );
  }

  String? _requiredVariable(AgentQuotaProviderId provider) =>
      switch (provider) {
        AgentQuotaProviderId.kimi => settings.environment.kimiApiKey,
        AgentQuotaProviderId.zai => settings.environment.zaiApiKey,
        AgentQuotaProviderId.minimax => settings.environment.minimaxApiKey,
        _ => null,
      };

  List<String> _searchTerms(AgentQuotaProviderId provider) => <String>[
    provider.label,
    provider.name,
    ...switch (provider) {
      AgentQuotaProviderId.claude => const <String>[
        'Claude Code Quotas',
        'Claude Default Quotas',
        'Claude Default in Usage',
        'Claude Accounts',
        'Claude CCS Profiles',
        'alias',
      ],
      AgentQuotaProviderId.codex => const <String>[
        'Codex Accounts',
        'CODEX_HOME',
      ],
      AgentQuotaProviderId.agy => const <String>['Additional Google Accounts'],
      AgentQuotaProviderId.kimi => const <String>[
        'Kimi API Key Variable',
        'Quota Credential Environment',
      ],
      AgentQuotaProviderId.zai => const <String>[
        'Z.ai API Key Variable',
        'Z.ai Base URL Variable',
        'Quota Credential Environment',
      ],
      AgentQuotaProviderId.minimax => const <String>[
        'MiniMax API Key Variable',
        'MiniMax API Host Variable',
        'Quota Credential Environment',
      ],
      _ => const <String>[],
    },
  ];

  void _setPinned(String pinKey, bool pinned) {
    unawaited(
      controller.setAgentQuotaPinned(
        hostId: hostId,
        pinKey: pinKey,
        pinned: pinned,
      ),
    );
  }

  List<Widget> _claude() => <Widget>[
    SettingsSwitchRow(
      title: 'Claude Default Quotas',
      description: 'Query the default Claude account separately from configured CCS profiles.',
      value: settings.claudeDefaultEnabled,
      secondary: _QuotaPinButton(
        pinned: settings.isQuotaPinned(.claude),
        enabled:
            settings.claudeDefaultEnabled &&
            settings.enabledProviders.contains(AgentQuotaProviderId.claude),
        onChanged: (pinned) =>
            _setPinned(AgentQuotaHostSettings.quotaPinKey(.claude), pinned),
      ),
      onChanged: (value) => unawaited(
        controller.setClaudeDefaultQuotaEnabled(hostId: hostId, value: value),
      ),
    ),
    SettingsSwitchRow(
      title: 'Claude Default in Usage',
      description: 'Include the default Claude account in Usage independently of quota polling.',
      value: settings.claudeDefaultShowInUsage,
      onChanged: (value) => unawaited(
        controller.setClaudeDefaultShowInUsage(hostId: hostId, value: value),
      ),
    ),
    AleraSettingRow(
      title: 'Claude Accounts',
      description: 'Add a CCS instance name or an absolute CLAUDE_CONFIG_DIR. Switch accounts from the quota card.',
      controlWidth: 420,
      child: _ClaudeProfilesControl(
        profiles: settings.claudeProfiles,
        isPinned: (profile) =>
            settings.isQuotaPinned(.claude, claudeAccountId: profile),
        onPinnedChanged: (profile, pinned) => _setPinned(
          AgentQuotaHostSettings.quotaPinKey(.claude, claudeAccountId: profile),
          pinned,
        ),
        onChanged: (profiles) => unawaited(
          controller.setClaudeQuotaProfiles(hostId: hostId, profiles: profiles),
        ),
      ),
    ),
  ];

  List<Widget> _codex() => <Widget>[
    AleraSettingRow(
      title: 'Codex Accounts',
      description: 'Each directory keeps its own CLI login, configuration, and history. The default account is retained.',
      controlWidth: 420,
      child: CodexQuotaProfilesControl(
        profiles: settings.codexProfiles,
        onChanged: (profiles) => unawaited(
          controller.setCodexQuotaProfiles(hostId: hostId, profiles: profiles),
        ),
      ),
    ),
  ];

  List<Widget> _agy() => <Widget>[
    AleraSettingRow(
      title: 'Additional Google Accounts',
      description: 'Registered accounts appear as unavailable until verified. No Google credentials are copied or changed.',
      controlWidth: 420,
      child: AgyQuotaProfilesControl(
        profiles: settings.agyProfiles,
        selectedAccountId: settings.selectedAgyAccountId,
        onSelected: (accountId) => unawaited(
          controller.setSelectedAgyAccount(
            hostId: hostId,
            accountId: accountId,
          ),
        ),
        onChanged: (profiles) => unawaited(
          controller.setAgyQuotaProfiles(hostId: hostId, profiles: profiles),
        ),
      ),
    ),
  ];

  List<Widget> _kimi() => <Widget>[
    _variable(
      key: const ValueKey<String>('kimi-api-key-variable'),
      title: 'Kimi API Key Variable',
      description: 'Environment variable read on the active host. The secret value is never stored by Alera.',
      value: settings.environment.kimiApiKey,
      hintText: 'KIMI_API_KEY',
      change: (value) => settings.environment.copyWith(kimiApiKey: value),
    ),
  ];

  List<Widget> _zai() => <Widget>[
    _variable(
      title: 'Z.ai API Key Variable',
      description: 'Environment variable read on the active host. The secret value is never stored by Alera.',
      value: settings.environment.zaiApiKey,
      hintText: 'ZAI_API_KEY',
      change: (value) => settings.environment.copyWith(zaiApiKey: value),
    ),
    _variable(
      title: 'Z.ai Base URL Variable',
      description:
          'Optional environment variable for the coding plan API base URL.',
      value: settings.environment.zaiBaseUrl,
      hintText: 'ZAI_BASE_URL',
      change: (value) => settings.environment.copyWith(zaiBaseUrl: value),
    ),
  ];

  List<Widget> _minimax() => <Widget>[
    _variable(
      title: 'MiniMax API Key Variable',
      description: 'Environment variable read on the active host. The secret value is never stored by Alera.',
      value: settings.environment.minimaxApiKey,
      hintText: 'MINIMAX_API_KEY',
      change: (value) => settings.environment.copyWith(minimaxApiKey: value),
    ),
    _variable(
      title: 'MiniMax API Host Variable',
      description: 'Optional environment variable selecting the global or china token plan endpoint.',
      value: settings.environment.minimaxApiHost,
      hintText: 'MINIMAX_API_HOST',
      change: (value) => settings.environment.copyWith(minimaxApiHost: value),
    ),
  ];

  /// A variable name with whether the host has it. The value is never read.
  Widget _variable({
    Key? key,
    required String title,
    required String description,
    required String value,
    required String hintText,
    required AgentQuotaEnvironmentSettings Function(String) change,
  }) {
    final present = environment[value];
    return Column(
      key: key,
      crossAxisAlignment: .stretch,
      children: <Widget>[
        SettingsTextRow(
          title: title,
          description: description,
          value: value,
          hintText: hintText,
          onChanged: (value) =>
              _saveEnvironment(controller, hostId, change(value)),
        ),
        Padding(
          padding: const EdgeInsets.only(right: AleraTokens.space16),
          child: Text(
            '$value · ${context.tr(quotaCredentialLabel(present))}',
            textAlign: .right,
            overflow: .ellipsis,
            style: AleraTokens.monoStyle.copyWith(
              color: present == true
                  ? AleraTokens.success
                  : AleraTokens.foregroundMuted,
            ),
          ),
        ),
      ],
    );
  }
}
