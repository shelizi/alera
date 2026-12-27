import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/document_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_tab_chip.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:uuid/uuid.dart';

/// Opens, renames and closes the tabs of one workspace, asking first where work
/// could be lost.
class const WorkspaceTabCommands({
  required final BuildContext context,
  required final WidgetRef ref,
  required final MobileRuntimeClient client,
  required final String runtimeId,
  required final String workspaceId,
}) {
  /// Returns the id of the new tab.
  Future<String> createTerminal() async {
    final session = await client.createTerminal(workspaceId, title: 'Terminal');
    // The pane attaches for itself, so release the one creation took.
    session.outputHandoff?.discard();
    await client.detachTerminal(session.attachment.sessionId);
    return session.tab.id;
  }

  Future<String> createAgent(MobileAgentTerminalChoice choice) async =>
      (await client.openAgentTerminal(
        workspaceId: workspaceId,
        choice: choice,
        clientMutationId: const Uuid().v4(),
      )).tabId;

  DocumentKey keyOf(WorkbenchDocument document) =>
      (runtimeId: runtimeId, workspaceId: workspaceId, path: document.path);

  /// Closes a terminal chosen outside its tab strip.
  Future<void> closeTerminal(String tabId) async {
    final terminals = terminalTabsProvider(runtimeId, workspaceId);
    try {
      final terminal = (await client.listTabs(workspaceId))
          .where((tab) => tab.id == tabId)
          .firstOrNull;
      if (!context.mounted) return;
      if (terminal != null) {
        final tab = WorkbenchTab(
          key: tabId,
          item: .terminal(tabId),
          title: terminal.displayTitle,
          pinned: terminal.isPinned,
          terminal: terminal,
        );
        if (!await confirmClose([tab])) return;
        await close(tab);
      }
    } on Object catch (error) {
      if (context.mounted) showError(context, error);
    }
    if (context.mounted) {
      ref
        ..invalidate(terminals)
        ..invalidate(hostCatalogProvider(runtimeId));
    }
  }

  /// Whether the user agrees to close [tabs].
  Future<bool> confirmClose(List<WorkbenchTab> tabs) async {
    final terminals = tabs.where((tab) => tab.terminal != null).toList();
    if (terminals.isNotEmpty) {
      final confirmed = await confirmAction(
        context,
        title: tabs.length == 1
            ? context.tr('Close {title}?', {'title': tabs.single.title})
            : context.tr('Close {count} tabs?', {'count': tabs.length}),
        message: terminals.length == 1
            ? 'Programs running in this terminal will stop.'
            : context.tr('Programs running in {count} terminals will stop.', {
                'count': terminals.length,
              }),
        action: tabs.length == 1 ? 'Close Tab' : 'Close Tabs',
      );
      if (!confirmed) return false;
    }
    for (final tab in tabs) {
      final document = tab.item.document;
      if (document == null || !document.isFile) continue;
      if (!context.mounted) return false;
      final draft = ref.read(documentDraftsProvider)[keyOf(document)];
      if (!await confirmDiscard(context, document.path, draft)) return false;
    }
    return context.mounted;
  }

  Future<void> close(WorkbenchTab tab) async {
    if (tab.terminal case final terminal?) return _closeTerminal(terminal);
    final document = tab.item.document!;
    if (document.isFile) {
      ref.read(documentDraftsProvider.notifier).discard(keyOf(document));
    }
    ref.read(workbenchPlaceControllerProvider.notifier).closeDocument(document);
  }

  Future<void> _closeTerminal(WorkspaceTabSummary tab) async {
    if (tab.hasTransferEvidence) {
      throw StateError(
        'This terminal was moved between workspaces. '
        'Close it from the desktop or mobile app.',
      );
    }
    try {
      await client.terminateObservedTerminal(tab);
    } on Object {
      // Its shell may have exited already; the tab can still be removed.
    }
    await client.removeObservedTab(tab);
  }
}
