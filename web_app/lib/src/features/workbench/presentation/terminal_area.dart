import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/presentation/document_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/terminal_pane.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The terminal tabs of one workspace, and the file opened beside them.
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
  bool _creating = false;

  TerminalTabsProvider get _provider =>
      terminalTabsProvider(widget.runtimeId, widget.workspaceId);

  WorkbenchPlaceController get _place =>
      ref.read(workbenchPlaceControllerProvider.notifier);

  void _select(String tabId) => _place.openTerminal(widget.workspaceId, tabId);

  Future<void> _create() async {
    setState(() => _creating = true);
    try {
      final session = await widget.client.createTerminal(
        widget.workspaceId,
        title: 'Terminal',
      );
      // The pane attaches for itself, so release the one creation took.
      session.outputHandoff?.discard();
      await widget.client.detachTerminal(session.attachment.sessionId);
      if (!mounted) return;
      _select(session.tab.id);
      ref.invalidate(_provider);
    } on Object catch (error) {
      if (!mounted) return;
      ScaffoldMessenger.of(context)
          .showSnackBar(SnackBar(content: Text('$error')));
    } finally {
      if (mounted) setState(() => _creating = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final tabs = ref.watch(_provider);
    final selectedId = ref.watch(
      workbenchPlaceControllerProvider.select((place) => place?.tabId),
    );
    final document = ref.watch(
      workbenchPlaceControllerProvider.select((place) => place?.document),
    );
    final showDocument =
        document != null &&
        ref.watch(
          workbenchPlaceControllerProvider.select(
            (place) => place?.showDocument ?? false,
          ),
        );
    final items = tabs.value;
    if (items == null) {
      return tabs.hasError
          ? AleraEmptyState(message: '${tabs.error}')
          : const Center(child: CircularProgressIndicator());
    }
    final selected =
        items.where((tab) => tab.id == selectedId).firstOrNull ??
        items.firstOrNull;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        SizedBox(
          height: AleraTokens.tabStripHeight,
          child: Row(
            children: [
              Flexible(
                child: ListView(
                  scrollDirection: .horizontal,
                  shrinkWrap: true,
                  padding: const EdgeInsets.all(AleraTokens.space6),
                  children: [
                    for (final tab in items)
                      Padding(
                        padding: const EdgeInsets.only(
                          right: AleraTokens.space4,
                        ),
                        child: ChoiceChip(
                          showCheckmark: false,
                          label: Text(tab.displayTitle),
                          selected: !showDocument && tab.id == selected?.id,
                          onSelected: (_) => _select(tab.id),
                        ),
                      ),
                    if (document != null)
                      InputChip(
                        showCheckmark: false,
                        avatar: Icon(
                          document.area == null
                              ? LucideIcons.fileText
                              : LucideIcons.fileDiff,
                          size: AleraTokens.space16,
                        ),
                        label: Text(document.name),
                        tooltip: document.path,
                        selected: showDocument,
                        onSelected: (_) =>
                            _place.openDocument(widget.workspaceId, document),
                        deleteButtonTooltipMessage: 'Close File',
                        onDeleted: _place.closeDocument,
                      ),
                  ],
                ),
              ),
              IconButton(
                tooltip: 'New Terminal',
                onPressed: _creating ? null : () => unawaited(_create()),
                icon: const Icon(LucideIcons.plus, size: AleraTokens.space16),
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
