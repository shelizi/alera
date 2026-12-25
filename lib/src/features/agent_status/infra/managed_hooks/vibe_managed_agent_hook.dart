part of '../managed_agent_hook_installer.dart';

final _vibeManagedAgentHookAdapter = _ManagedAgentHookAdapter(
  runtimeOnlyStatus: (service) => service._vibeRuntimeOnlyStatus(),
);

extension _VibeManagedAgentHook on ManagedAgentHookInstallService {
  ManagedAgentHookInstallStatus _vibeRuntimeOnlyStatus() {
    return ManagedAgentHookInstallStatus(
      agentType: .vibe,
      state: .notInstalled,
      configPath: p.join(_homeDirectory, '.vibe', 'hooks.toml'),
      managedHooksPresent: false,
      detail:
          'Mistral Vibe hooks are managed by the runtime host in hooks.toml.',
    );
  }
}
