import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/document_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/new_tab_button.dart';
import 'package:alera_web/src/features/workbench/presentation/tab_strip.dart';
import 'package:alera_web/src/features/workbench/presentation/terminal_pane.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:uuid/uuid.dart';

/// The terminal tabs of one workspace, and the files opened beside them.
class const TerminalArea({
  super.key,
  required final MobileRuntimeClient client,
  required final String runtimeId,
  required final String workspaceId,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<TerminalArea> createState() => _TerminalAreaState();
}

class _TerminalAreaState extends ConsumerState<TerminalArea> {
  // Shells often put a whole path in their title.
  static const _maxTitleWidth = 180.0;

  bool _busy = false;

  TerminalTabsProvider get _provider =>
      terminalTabsProvider(widget.runtimeId, widget.workspaceId);

  WorkbenchPlaceController get _place =>
      ref.read(workbenchPlaceControllerProvider.notifier);

  void _select(String tabId) => _place.openTerminal(widget.workspaceId, tabId);

  Future<void> _run(Future<void> Function() action) async {
    setState(() => _busy = true);
    try {
      await action();
    } on Object catch (error) {
      if (mounted) showError(context, error);
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        ref.invalidate(_provider);
      }
    }
  }

  Future<void> _create() => _run(() async {
    final session = await widget.client.createTerminal(
      widget.workspaceId,
      title: 'Terminal',
    );
    // The pane attaches for itself, so release the one creation took.
    session.outputHandoff?.discard();
    await widget.client.detachTerminal(session.attachment.sessionId);
    if (mounted) _select(session.tab.id);
  });

  Future<void> _createAgent(MobileAgentTerminalChoice choice) => _run(() async {
    final result = await widget.client.openAgentTerminal(
      workspaceId: widget.workspaceId,
      choice: choice,
      clientMutationId: const Uuid().v4(),
    );
    if (mounted) _select(result.tabId);
  });

  Future<void> _rename(WorkspaceTabSummary tab) async {
    final name = await askName(
      context,
      title: 'Rename Tab',
      current: tab.displayTitle,
    );
    if (name == null || !mounted) return;
    await _run(() => widget.client.renameTab(tab.id, name));
  }

  Future<void> _close(WorkspaceTabSummary tab) async {
    final confirmed = await confirmAction(
      context,
      title: 'Close ${tab.displayTitle}?',
      message: 'Programs running in this terminal will stop.',
      action: 'Close Tab',
    );
    if (!confirmed || !mounted) return;
    await _run(() async {
      if (tab.hasTransferEvidence) {
        throw StateError(
          'This terminal was moved between workspaces. '
          'Close it from the desktop or mobile app.',
        );
      }
      try {
        await widget.client.terminateObservedTerminal(tab);
      } on Object {
        // Its shell may have exited already; the tab can still be removed.
      }
      await widget.client.removeObservedTab(tab);
    });
  }

  DocumentKey _key(WorkbenchDocument document) => (
    runtimeId: widget.runtimeId,
    workspaceId: widget.workspaceId,
    path: document.path,
  );

  Future<void> _closeDocument(WorkbenchDocument document) async {
    if (document.isFile) {
      final key = _key(document);
      final draft = ref.read(documentDraftsProvider)[key];
      if (!await confirmDiscard(context, document.path, draft)) return;
      if (!mounted) return;
      if (draft != null) {
        ref.read(documentDraftsProvider.notifier).discard(key);
      }
    }
    _place.closeDocument(document);
  }

  @override
  Widget build(BuildContext context) {
    final tabs = ref.watch(_provider);
    final place = ref.watch(workbenchPlaceControllerProvider);
    final drafts = ref.watch(documentDraftsProvider);
    final agents = {
      for (final agent
          in ref
                  .watch(hostCatalogProvider(widget.runtimeId))
                  .value
                  ?.agentsOf(widget.workspaceId) ??
              const <AgentPresenceSummary>[])
        agent.tabId: agent,
    };
    final document = place?.document;
    final showDocument = document != null && place!.showDocument;
    final items = tabs.value;
    if (items == null) {
      return tabs.hasError
          ? AleraEmptyState(message: '${tabs.error}')
          : const Center(child: CircularProgressIndicator());
    }
    final selected =
        items.where((tab) => tab.id == place?.tabId).firstOrNull ??
        items.firstOrNull;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        SizedBox(
          height: AleraTokens.tabStripHeight,
          child: Row(
            children: [
              Flexible(
                child: TabStrip(
                  selected: showDocument ? document : selected?.id,
                  tabs: [
                    for (final tab in items)
                      (
                        tab.id,
                        InputChip(
                          showCheckmark: false,
                          avatar: switch (agents[tab.id]) {
                            final agent? => AgentRunStateIndicator(
                              status: agent,
                            ),
                            null => null,
                          },
                          label: ConstrainedBox(
                            constraints: const BoxConstraints(
                              maxWidth: _maxTitleWidth,
                            ),
                            child: Text(tab.displayTitle, overflow: .ellipsis),
                          ),
                          tooltip: tab.displayTitle,
                          selected: !showDocument && tab.id == selected?.id,
                          onSelected: (_) => _select(tab.id),
                          deleteButtonTooltipMessage: 'Close Tab',
                          onDeleted: _busy
                              ? null
                              : () => unawaited(_close(tab)),
                        ),
                      ),
                    for (final open in place?.documents ?? const [])
                      (
                        open,
                        InputChip(
                          showCheckmark: false,
                          avatar: Icon(
                            open.isFile
                                ? LucideIcons.fileText
                                : LucideIcons.fileDiff,
                            size: AleraTokens.space16,
                          ),
                          label: Text(
                            open.isFile &&
                                    (drafts[_key(open)]?.modified ?? false)
                                ? '${open.name} *'
                                : open.name,
                          ),
                          tooltip: open.path,
                          selected: showDocument && open == document,
                          onSelected: (_) =>
                              _place.openDocument(widget.workspaceId, open),
                          deleteButtonTooltipMessage: 'Close File',
                          onDeleted: () => unawaited(_closeDocument(open)),
                        ),
                      ),
                  ],
                ),
              ),
              NewTabButton(
                runtimeId: widget.runtimeId,
                enabled: !_busy,
                onTerminal: () => unawaited(_create()),
                onAgent: (choice) => unawaited(_createAgent(choice)),
              ),
              if (!showDocument &&
                  selected != null &&
                  widget.client.supportsPromptFileUpload)
                IconButton(
                  tooltip: 'Attach Files',
                  onPressed: ref.read(terminalTransferProvider).pick,
                  icon: const Icon(
                    LucideIcons.paperclip,
                    size: AleraTokens.space16,
                  ),
                ),
              if (!showDocument &&
                  selected != null &&
                  widget.client.supportsTabRename)
                IconButton(
                  tooltip: 'Rename Tab',
                  onPressed: _busy ? null : () => unawaited(_rename(selected)),
                  icon: const Icon(
                    LucideIcons.pencil,
                    size: AleraTokens.space16,
                  ),
                ),
            ],
          ),
        ),
        const Divider(height: 1),
        Expanded(
          child: showDocument
              ? DocumentPane(
                  key: ValueKey(document),
                  runtimeId: widget.runtimeId,
                  workspaceId: widget.workspaceId,
                  document: document,
                )
              : selected == null
              ? const AleraEmptyState(
                  icon: LucideIcons.squareTerminal,
                  message: 'This workspace has no terminals yet.',
                )
              : TerminalPane(
                  key: ValueKey(selected.id),
                  client: widget.client,
                  tabId: selected.id,
                ),
        ),
      ],
    );
  }
}
