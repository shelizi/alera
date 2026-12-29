import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_session_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/workspace_tab_visit_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'tabs_controller.g.dart';

/// Tabs of one workspace. The mobile app shows one tab at a time; splits stay
/// a desktop concept.
@riverpod
class TabsController extends _$TabsController {
  final Map<String, String> _runtimeTitles = <String, String>{};

  @override
  Future<List<WorkspaceTabSummary>> build(
    String hostId,
    String workspaceId,
  ) async {
    var active = true;
    ref.onDispose(() => active = false);
    final visits = ref.read(workspaceTabVisitCacheProvider);
    final scope = (hostId, workspaceId);
    final client = await ref.watch(terminalClientProvider(hostId).future);
    if (!active || !ref.mounted) return const [];
    final subscription = client.events.listen((event) {
      if (!active || !ref.mounted) return;
      if (event.name == 'workspaceTabsChanged') {
        final changedWorkspace = event.payload['workspaceId'];
        if (changedWorkspace is String &&
            changedWorkspace.isNotEmpty &&
            changedWorkspace != workspaceId) {
          return;
        }
        ref.invalidateSelf();
      } else if (client.supportsTerminalTitles &&
          event.name == 'terminalTitleChanged') {
        _applyRuntimeTitleEvent(event, client, visits);
      }
    });
    ref.onDispose(subscription.cancel);
    final tabs = await client.listTabs(workspaceId);
    if (!active || !ref.mounted) return tabs;
    if (!client.supportsTerminalTitles) {
      _runtimeTitles.clear();
      visits.recordTabs(scope, client, tabs);
      return tabs;
    }
    final tabIds = <String>{for (final tab in tabs) tab.id};
    _runtimeTitles.removeWhere((tabId, _) => !tabIds.contains(tabId));
    for (final tab in tabs) {
      final runtimeTitle = tab.runtimeTitle;
      if (runtimeTitle != null) {
        _runtimeTitles[tab.id] = runtimeTitle;
      }
    }
    final resolved = <WorkspaceTabSummary>[
      for (final tab in tabs)
        if (_runtimeTitles[tab.id] case final String runtimeTitle)
          tab.copyWithRuntimeTitle(runtimeTitle)
        else
          tab,
    ];
    visits.recordTabs(scope, client, resolved);
    return resolved;
  }

  void _applyRuntimeTitleEvent(
    MobileRuntimeEvent event,
    MobileTerminalClient client,
    WorkspaceTabVisitCache visits,
  ) {
    final eventWorkspaceId = event.payload['workspaceId'];
    final tabId = event.payload['tabId'];
    final title = event.payload['title'];
    if (eventWorkspaceId != workspaceId ||
        tabId is! String ||
        title is! String) {
      return;
    }
    _runtimeTitles[tabId] = title;
    final tabs = state.value;
    if (tabs == null || !tabs.any((tab) => tab.id == tabId)) {
      return;
    }
    // Do not promote a previous list to a confirmed result during a refresh.
    if (state.isLoading || state.hasError) return;
    final updated = <WorkspaceTabSummary>[
      for (final tab in tabs)
        if (tab.id == tabId) tab.copyWithRuntimeTitle(title) else tab,
    ];
    visits.recordTabs((hostId, workspaceId), client, updated);
    state = AsyncData(updated);
  }

  /// Creates a terminal tab titled after the next free "Terminal N" slot and
  /// returns its tab id.
  Future<String> createTerminalTab() async {
    final client = await ref.read(terminalClientProvider(hostId).future);
    final existing = await future;
    final terminalCount = existing.where((tab) => tab.isTerminal).length;
    final session = await client.createTerminal(
      workspaceId,
      title: 'Terminal ${terminalCount + 1}',
    );
    // The attach that follows owns the session; creating must not keep this
    // controller attached.
    await client.detachTerminal(session.attachment.sessionId);
    ref.invalidateSelf();
    return session.tab.id;
  }

  Future<String> createAgentTab(
    MobileAgentTerminalChoice choice,
    String mutationId,
  ) async {
    final client = await ref.read(workspaceClientProvider(hostId).future);
    if (!ref.mounted ||
        client is! MobileAgentTerminalClient ||
        !(client as MobileAgentTerminalClient).supportsAgentTerminals) {
      throw UnsupportedError('Update the paired Host for Agent tabs.');
    }
    try {
      final launch = await (client as MobileAgentTerminalClient)
          .openAgentTerminal(
            workspaceId: workspaceId,
            choice: choice,
            clientMutationId: mutationId,
          );
      if (launch.tabId.isEmpty || launch.agentType != choice.agentType) {
        throw StateError('Host did not confirm the selected Agent tab.');
      }
      return launch.tabId;
    } finally {
      // A response can be lost after the Host committed the tab. Refresh the
      // list even on error; the UI retains the exact mutation ID for retry.
      if (ref.mounted) ref.invalidateSelf();
    }
  }

  /// This never sends an Agent launch request, even when the receipt is gone.
  Future<String?> findExistingAgentTab(
    MobileAgentTerminalChoice choice,
    String mutationId,
  ) async {
    final client = await ref.read(workspaceClientProvider(hostId).future);
    if (!ref.mounted ||
        client is! MobileAgentTerminalReceiptClient ||
        !(client as MobileAgentTerminalReceiptClient)
            .supportsAgentTerminalReceipts) {
      return null;
    }
    final receipt = await (client as MobileAgentTerminalReceiptClient)
        .findAgentTerminalReceipt(
          workspaceId: workspaceId,
          choice: choice,
          clientMutationId: mutationId,
        );
    if (!ref.mounted || receipt == null) return null;
    if (receipt.tabId.isEmpty || receipt.agentType != choice.agentType) {
      throw StateError('Host did not confirm the selected Agent receipt.');
    }
    final terminals = await ref.read(terminalClientProvider(hostId).future);
    if (!ref.mounted) return null;
    final tabs = await terminals.listTabs(workspaceId);
    if (!ref.mounted) return null;
    final exists = tabs.any(
      (tab) =>
          tab.id == receipt.tabId &&
          tab.workspaceId == workspaceId &&
          tab.isTerminal,
    );
    if (!exists) return null;
    return receipt.tabId;
  }

  Future<bool> closeTab(WorkspaceTabSummary tab) async {
    if (tab.hasMalformedTransferEvidence) {
      throw StateError(
        'The Terminal transfer receipt is malformed. Preserve this Tab and inspect its original Host record before closing.',
      );
    }
    if (tab.isTerminal && tab.hasTransferEvidence) {
      // Capture the *original, already rendered* phone view before any await
      // or Host lookup. A background tab must first be opened and attached;
      // never manufacture an attachment solely to authorize its deletion.
      final provider = terminalSessionControllerProvider(hostId, tab.id);
      if (!ref.exists(provider)) {
        throw StateError(
          'Open the moved Terminal on this phone before closing it.',
        );
      }
      final originalView = ref.read(provider.notifier);
      final observedAttachment = originalView.observedAttachedView;
      if (observedAttachment == null) {
        throw StateError(
          'The moved Terminal is not attached to a verified phone view.',
        );
      }
      final workspaceClient = await ref.read(
        workspaceClientProvider(hostId).future,
      );
      if (!ref.mounted) return false;
      if (!ref.exists(provider) ||
          !identical(ref.read(provider.notifier), originalView) ||
          originalView.observedAttachedView != observedAttachment) {
        // The same logical View ID may have moved to a different Socket
        // while resolving the Workspace client. That new attachment is
        // not the one that initiated this Tab Close.
        throw StateError(
          'Terminal view reattached while preparing Close. Retry from the current visible view.',
        );
      }
      if (workspaceClient is! MobileObservedViewLeaseTabRemoval) {
        throw StateError(
          'This mobile runtime cannot safely close a moved Terminal.',
        );
      }
      // Unlike a never-moved tab, DO NOT call terminal.terminate first:
      // Host tab.remove performs the receipt/PTY/last-view check and closes
      // the process in one guarded serialized operation.
      await (workspaceClient as MobileObservedViewLeaseTabRemoval)
          .removeObservedTabWithViewLease(tab, observedAttachment.viewLeaseId);
      if (ref.mounted) {
        ref.read(workspaceTabVisitCacheProvider).forgetTab((
          hostId,
          workspaceId,
        ), tab.id);
        ref.invalidateSelf();
      }
      return true;
    }
    final client = await ref.read(terminalClientProvider(hostId).future);
    if (!ref.mounted) {
      return false;
    }
    if (tab.isTerminal) {
      try {
        if (client is MobileObservedTerminalTermination) {
          await (client as MobileObservedTerminalTermination)
              .terminateObservedTerminal(tab);
        } else if (tab.hasTransferEvidence) {
          throw StateError(
            'This Terminal moved to another workspace. Update the mobile client before closing it.',
          );
        } else {
          await client.terminateSession(tab.terminalSessionId);
        }
      } on Object {
        // Legacy never-moved tabs may already have an exited PTY; deleting
        // their durable tab still makes sense. A moved Terminal is different:
        // rejection can mean this window owns an obsolete transfer receipt.
        if (tab.hasTransferEvidence) rethrow;
      }
    }
    if (!ref.mounted) {
      return false;
    }
    final workspaceClient = await ref.read(
      workspaceClientProvider(hostId).future,
    );
    if (workspaceClient is MobileObservedTabRemoval) {
      await (workspaceClient as MobileObservedTabRemoval).removeObservedTab(
        tab,
      );
    } else if (tab.hasTransferEvidence) {
      throw StateError(
        'This Terminal changed workspaces. Refresh before deleting it.',
      );
    } else {
      await workspaceClient.removeTab(tab.id);
    }
    if (ref.mounted) {
      ref.read(workspaceTabVisitCacheProvider).forgetTab((
        hostId,
        workspaceId,
      ), tab.id);
      ref.invalidateSelf();
    }
    return true;
  }

  Future<void> generateTitle(WorkspaceTabSummary tab) async {
    final client = await ref.read(workspaceClientProvider(hostId).future);
    if (client is! MobileAgentTitleClient) {
      throw UnsupportedError('This runtime cannot generate agent titles.');
    }
    await (client as MobileAgentTitleClient).generateAgentTitle(tab);
    if (ref.mounted) ref.invalidateSelf();
  }

  Future<void> useAutomaticTitle(WorkspaceTabSummary tab) async {
    final client = await ref.read(workspaceClientProvider(hostId).future);
    if (client is! MobileAutomaticTabTitleClient) {
      throw UnsupportedError('This runtime cannot name tabs.');
    }
    await (client as MobileAutomaticTabTitleClient).useAutomaticTabTitle(tab);
    if (ref.mounted) ref.invalidateSelf();
  }

  Future<void> setPinned(WorkspaceTabSummary tab, bool pinned) async {
    if (tab.workspaceId != workspaceId || !tab.canPin) {
      throw StateError('Refresh the observed Terminal before pinning.');
    }
    final client = await ref.read(workspaceClientProvider(hostId).future);
    if (!ref.mounted) return;
    if (client is! MobileObservedTabPinClient ||
        !(client as MobileObservedTabPinClient).supportsTabPin) {
      throw UnsupportedError('Update the paired Host for Terminal pins.');
    }
    try {
      await (client as MobileObservedTabPinClient).setObservedTabPinned(
        tab,
        pinned,
      );
    } finally {
      if (ref.mounted) ref.invalidateSelf();
    }
  }

  Future<void> renameTab(WorkspaceTabSummary tab, String title) async {
    final client = await ref.read(workspaceClientProvider(hostId).future);
    await client.renameTab(tab.id, title);
    ref.invalidateSelf();
  }
}
