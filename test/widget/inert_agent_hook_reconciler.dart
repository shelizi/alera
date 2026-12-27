import 'package:alera/src/features/agent_status/application/agent_hook_reconciliation_service.dart';
import 'package:alera/src/features/agent_status/infra/managed_agent_hook_installer.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';

/// Keeps a test that shows the whole Shell away from the hook files in the
/// home of whoever runs it. The real reconciler edits them, and with the
/// default settings it removes the installed hooks.
class const InertAgentHookReconciler() implements AgentHookReconciler {
  @override
  Future<List<ManagedAgentHookInstallStatus>> reconcile(
    AgentStatusHookSettings settings,
  ) async => const <ManagedAgentHookInstallStatus>[];
}
