part of '../managed_agent_hook_installer.dart';

final _grokManagedAgentHookAdapter = _ManagedAgentHookAdapter(
  jsonDescriptor: (service, scriptFileName, scriptPath) => service
      ._grokDescriptor(scriptFileName: scriptFileName, scriptPath: scriptPath),
  jsonStatus: (service, agentType) =>
      service._statusForGrokDescriptors(agentType),
  jsonInstall: (service, agentType) =>
      service._installGrokDescriptors(agentType),
  jsonRemove: (service, agentType) => service._removeGrokDescriptors(agentType),
);

extension _GrokManagedAgentHook on ManagedAgentHookInstallService {
  ManagedAgentHookInstallStatus _statusForGrokDescriptors(
    AgentType agentType,
  ) => _combineGrokStatuses(
    agentType,
    _grokDescriptors().map(
      (descriptor) => _statusForJsonDescriptor(agentType, descriptor),
    ),
  );

  ManagedAgentHookInstallStatus _installGrokDescriptors(AgentType agentType) =>
      _combineGrokStatuses(
        agentType,
        _grokDescriptors().map(
          (descriptor) => _installJsonDescriptor(agentType, descriptor),
        ),
      );

  ManagedAgentHookInstallStatus _removeGrokDescriptors(AgentType agentType) =>
      _combineGrokStatuses(
        agentType,
        _grokDescriptors().map(
          (descriptor) => _removeJsonDescriptor(agentType, descriptor),
        ),
      );

  ManagedAgentHookInstallStatus _combineGrokStatuses(
    AgentType agentType,
    Iterable<ManagedAgentHookInstallStatus> results,
  ) {
    final statuses = results.toList(growable: false);
    String? detail;
    for (final status in statuses) {
      if (status.detail != null) {
        detail = status.detail;
        break;
      }
    }
    final state = statuses.any((status) => status.state == .error)
        ? ManagedAgentHookInstallState.error
        : statuses.every((status) => status.state == .installed)
        ? ManagedAgentHookInstallState.installed
        : statuses.any((status) => status.managedHooksPresent)
        ? ManagedAgentHookInstallState.partial
        : ManagedAgentHookInstallState.notInstalled;
    return ManagedAgentHookInstallStatus(
      agentType: agentType,
      state: state,
      configPath: statuses.map((status) => status.configPath).join('; '),
      managedHooksPresent: statuses.any((status) => status.managedHooksPresent),
      detail: detail,
    );
  }

  List<_AgentHookDescriptor> _grokDescriptors() {
    final extension = _platform == ManagedAgentHookPlatform.windows
        ? 'cmd'
        : 'sh';
    final scriptFileName = 'alera-grok-hook.$extension';
    final scriptPath = p.join(
      _homeDirectory,
      '.alera',
      'agent-hooks',
      scriptFileName,
    );
    final homes = resolveGrokHomes(
      homeDirectory: _homeDirectory,
      environment: _environment,
      windows: _platform == ManagedAgentHookPlatform.windows,
      configuredExecutablePath: _grokExecutablePath,
    );
    return <_AgentHookDescriptor>[
      for (final home in homes)
        _grokDescriptor(
          scriptFileName: scriptFileName,
          scriptPath: scriptPath,
          resolvedHome: home,
        ),
    ];
  }

  _AgentHookDescriptor _grokDescriptor({
    required String scriptFileName,
    required String scriptPath,
    String? resolvedHome,
  }) {
    final grokHome =
        resolvedHome ??
        resolveGrokHome(
          homeDirectory: _homeDirectory,
          environment: _environment,
          windows: _platform == ManagedAgentHookPlatform.windows,
          configuredExecutablePath: _grokExecutablePath,
        );
    return _AgentHookDescriptor(
      agentType: .grok,
      configPath: p.join(grokHome, 'hooks', 'alera-status.json'),
      configLabel: 'Grok Build alera-status.json',
      scriptFileName: scriptFileName,
      scriptPath: scriptPath,
      eventEnvVar: 'ALERA_GROK_EVENT',
      configShape: .hooks,
      definitionShape: .nestedCommand,
      events: const <_ManagedHookEvent>[
        _ManagedHookEvent('SessionStart'),
        _ManagedHookEvent('UserPromptSubmit'),
        _ManagedHookEvent('PreToolUse', matcher: '*'),
        _ManagedHookEvent('PostToolUse', matcher: '*'),
        _ManagedHookEvent('PostToolUseFailure', matcher: '*'),
        _ManagedHookEvent('Notification'),
        _ManagedHookEvent('SubagentStart'),
        _ManagedHookEvent('SubagentStop'),
        _ManagedHookEvent('Stop'),
        _ManagedHookEvent('StopFailure'),
        _ManagedHookEvent('StopCancelled'),
        _ManagedHookEvent('SessionEnd'),
      ],
    );
  }
}
