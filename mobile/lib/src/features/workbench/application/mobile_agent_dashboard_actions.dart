import 'dart:math';

import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';

/// Resolve all three Host identities, never a title or a tab ID alone.
WorkspaceTabSummary requireDashboardAgentTab(
  Iterable<WorkspaceTabSummary> tabs,
  AgentPresenceSummary presence,
) {
  final matches = tabs.where(
    (tab) =>
        tab.isTerminal &&
        tab.id == presence.tabId &&
        tab.workspaceId == presence.workspaceId &&
        tab.terminalSessionId == presence.terminalSessionId,
  );
  if (matches.length != 1) {
    throw StateError('Agent terminal changed. Refresh the dashboard.');
  }
  return matches.single;
}

/// A dashboard is not an attached terminal view. Transferred tabs must
/// therefore be opened and closed through the existing view-bound workflow.
Future<void> closeDashboardAgent({
  required MobileTerminalClient terminalClient,
  required MobileWorkspaceClient workspaceClient,
  required AgentPresenceSummary presence,
}) async {
  if (!workspaceClient.supportsWorkspaceMutations ||
      terminalClient is! MobileObservedTerminalTermination ||
      workspaceClient is! MobileObservedTabRemoval) {
    throw UnsupportedError('This Host cannot safely close an observed agent.');
  }
  final tab = requireDashboardAgentTab(
    await terminalClient.listTabs(presence.workspaceId),
    presence,
  );
  if (tab.hasTransferEvidence) {
    throw StateError('Open the moved terminal and close it from its tab.');
  }
  // Do not remove a durable tab after an uncertain or rejected termination.
  await (terminalClient as MobileObservedTerminalTermination)
      .terminateObservedTerminal(tab);
  await (workspaceClient as MobileObservedTabRemoval).removeObservedTab(tab);
}

/// Do not attach a view, send arbitrary bytes, or close the Terminal.
Future<void> interruptDashboardAgent({
  required MobileTerminalClient terminalClient,
  required AgentPresenceSummary presence,
}) async {
  if (terminalClient is! MobileVerifiedAgentInterruptClient ||
      !(terminalClient as MobileVerifiedAgentInterruptClient)
          .supportsVerifiedAgentInterrupt) {
    throw UnsupportedError(
      'Update the paired Host for verified Agent interrupts.',
    );
  }
  if (!presence.canInterrupt) {
    throw StateError('Refresh the active Agent before interrupting.');
  }
  final tab = requireDashboardAgentTab(
    await terminalClient.listTabs(presence.workspaceId),
    presence,
  );
  if (tab.hasTransferEvidence) {
    throw StateError(
      'Open the moved Terminal to interrupt it from its original view.',
    );
  }
  await (terminalClient as MobileVerifiedAgentInterruptClient)
      .interruptObservedAgent(presence);
}

/// Do not attach a Terminal or translate an unavailable capability into
/// generic keystrokes. The Host rechecks the exact activation and idle epoch.
Future<void> steerDashboardAgent({
  required MobileTerminalClient terminalClient,
  required AgentPresenceSummary presence,
  required String prompt,
}) async {
  if (terminalClient is! MobileVerifiedAgentSteerClient ||
      !(terminalClient as MobileVerifiedAgentSteerClient)
          .supportsVerifiedAgentSteer) {
    throw UnsupportedError('Update the Host for direct Agent instructions.');
  }
  if (!presence.canSteer || !isValidMobileAgentInstruction(prompt)) {
    throw StateError('Select a verified idle Agent and a valid instruction.');
  }
  final tab = requireDashboardAgentTab(
    await terminalClient.listTabs(presence.workspaceId),
    presence,
  );
  final owner = tab.contextOwner;
  if (tab.hasTransferEvidence ||
      tab.payload['automationOwned'] == true ||
      (owner != null && !owner.matches(presence.contextOwner!))) {
    throw StateError('Agent ownership changed. Open its Terminal to continue.');
  }
  await (terminalClient as MobileVerifiedAgentSteerClient).steerObservedAgent(
    presence,
    prompt,
  );
}

/// Pin is a shared Terminal property. Keep the observed desired state and
/// use the existing revision CAS; never overwrite the whole tab payload.
Future<void> setDashboardAgentPinned({
  required MobileTerminalClient terminalClient,
  required MobileWorkspaceClient workspaceClient,
  required AgentPresenceSummary presence,
  required bool observedPinned,
  required bool pinned,
}) async {
  if (workspaceClient is! MobileObservedTabPinClient ||
      !(workspaceClient as MobileObservedTabPinClient).supportsTabPin ||
      !workspaceClient.supportsWorkspaceMutations) {
    throw UnsupportedError('Update the Host for shared Agent pins.');
  }
  final tab = requireDashboardAgentTab(
    await terminalClient.listTabs(presence.workspaceId),
    presence,
  );
  if (!tab.canPin ||
      tab.hasTransferEvidence ||
      tab.isPinned != observedPinned ||
      tab.isPinned == pinned) {
    throw StateError('Agent pin or ownership changed. Refresh the dashboard.');
  }
  await (workspaceClient as MobileObservedTabPinClient).setObservedTabPinned(
    tab,
    pinned,
  );
}

/// An immutable launch request owns a single idempotency identity. Retries
/// must use this exact request rather than minting a second Agent.
class const DashboardAgentLaunchRequest({
  required final String workspaceId,
  required final String profileId,
  required final String prompt,
  required final String mutationId,
}) {
  factory create({
    required String workspaceId,
    required String profileId,
    required String prompt,
  }) {
    final random = Random.secure();
    final nonce = List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
    return DashboardAgentLaunchRequest(
      workspaceId: workspaceId,
      profileId: profileId,
      prompt: prompt.trim(),
      mutationId: 'mobile-dashboard-agent-$nonce',
    );
  }

  Future<AgentProfileLaunchResult> submit(MobileWorkspaceClient client) async {
    if (!client.supportsWorkspaceMutations ||
        !client.supportsIdempotentAgentProfileLaunch) {
      throw UnsupportedError(
        'Update Alera on this Host for safe agent launch.',
      );
    }
    if (workspaceId.isEmpty || profileId.isEmpty || prompt.trim().isEmpty) {
      throw ArgumentError('Select a workspace, an agent profile and a prompt.');
    }
    return client.launchAgentProfile(
      workspaceId: workspaceId,
      profileId: profileId,
      prompt: prompt,
      clientMutationId: mutationId,
    );
  }
}
