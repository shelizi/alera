import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/workspace_stashes.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/diff_view.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Saves the changes of a workspace for later, and brings them back.
class const StashesDialog({
  super.key,
  required final WorkspaceStashes stashes,

  /// Called after every change, even a failed one.
  required final VoidCallback onChanged,
}) extends StatefulWidget {
  @override
  State<StashesDialog> createState() => _StashesDialogState();
}

class _StashesDialogState extends State<StashesDialog> {
  final _message = TextEditingController();
  late var _state = widget.stashes.load();
  ({MobileGitStashItem item, String patch, bool truncated})? _preview;
  bool _busy = false;
  String? _error;

  @override
  void dispose() {
    _message.dispose();
    super.dispose();
  }

  Future<void> _run(Future<void> Function() action) async {
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await action();
    } on Object catch (error) {
      _error = errorText(error);
    }
    if (mounted) setState(() => _busy = false);
  }

  Future<void> _change(Future<void> Function() change) async {
    await _run(change);
    widget.onChanged();
    if (mounted) {
      setState(() {
        _preview = null;
        _state = widget.stashes.load();
      });
    }
  }

  Future<void> _drop(MobileGitStashState state, MobileGitStashItem item) async {
    final confirmed = await confirmAction(
      context,
      title: 'Drop This Stash?',
      message: '${item.message}\n${context.tr('Its changes will be lost.')}',
      action: 'Drop',
    );
    if (confirmed && mounted) {
      await _change(() => widget.stashes.drop(state, item));
    }
  }

  Future<void> _show(MobileGitStashItem item) => _run(() async {
    final (:patch, :truncated) = await widget.stashes.preview(item);
    _preview = (item: item, patch: patch, truncated: truncated);
  });

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Tr('Stashes'),
    content: SizedBox(
      width: AleraWebTokens.paletteWidth,
      height: AleraWebTokens.paletteHeight,
      child: FutureBuilder(
        future: _state,
        builder: (context, snapshot) => switch (snapshot) {
          AsyncSnapshot(error: final error?) => AleraEmptyState(
            message: context.tr(errorText(error)),
          ),
          AsyncSnapshot(data: final state?) => _content(
            state,
            enabled: !_busy && snapshot.connectionState == .done,
          ),
          _ => const Center(child: ManagementSpinner.indeterminate()),
        },
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const Tr('Close'),
      ),
    ],
  );

  Widget _content(MobileGitStashState state, {required bool enabled}) {
    final client = widget.stashes.client;
    final change = enabled && state.canMutate;
    final preview = _preview;
    final save = change && state.trackedChanges
        ? () => unawaited(
            _change(() async {
              await widget.stashes.save(state, _message.text.trim());
              _message.clear();
            }),
          )
        : null;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Row(
          spacing: AleraTokens.space8,
          children: [
            Expanded(
              child: TextField(
                controller: _message,
                decoration: InputDecoration(hintText: context.tr('Message')),
                onSubmitted: (_) => save?.call(),
              ),
            ),
            FilledButton(onPressed: save, child: const Tr('Stash Changes')),
          ],
        ),
        const SizedBox(height: AleraTokens.space8),
        SizedBox(
          height: 1,
          child: enabled ? const Divider() : const LinearProgressIndicator(),
        ),
        if (_error case final error?)
          Text(error, style: const TextStyle(color: AleraTokens.error)),
        Expanded(
          child: state.items.isEmpty
              ? AleraEmptyState(message: context.tr('No stashes.'))
              : ListView(
                  children: [
                    for (final item in state.items)
                      ListTile(
                        key: ValueKey(item.oid),
                        dense: true,
                        contentPadding: EdgeInsets.zero,
                        selected: item.oid == preview?.item.oid,
                        title: Text(item.message, overflow: .ellipsis),
                        trailing: Row(
                          mainAxisSize: .min,
                          children: [
                            IconAction(
                              tooltip: 'Apply',
                              icon: LucideIcons.archiveRestore,
                              onPressed: change
                                  ? () => unawaited(
                                      _change(
                                        () => widget.stashes.apply(state, item),
                                      ),
                                    )
                                  : null,
                            ),
                            if (client.supportsWorkspaceGitStashManage) ...[
                              IconAction(
                                tooltip: 'Apply and Drop',
                                icon: LucideIcons.packageOpen,
                                onPressed: change
                                    ? () => unawaited(
                                        _change(
                                          () => widget.stashes.pop(state, item),
                                        ),
                                      )
                                    : null,
                              ),
                              IconAction(
                                tooltip: 'Drop',
                                icon: LucideIcons.trash2,
                                onPressed: change
                                    ? () => unawaited(_drop(state, item))
                                    : null,
                              ),
                            ],
                          ],
                        ),
                        onTap:
                            enabled && client.supportsWorkspaceGitStashPreview
                            ? () => unawaited(_show(item))
                            : null,
                      ),
                  ],
                ),
        ),
        if (preview != null) ...[
          const Divider(height: 1),
          Expanded(
            flex: 2,
            child: DiffView(
              files: [
                (path: '', patch: preview.patch, truncated: preview.truncated),
              ],
            ),
          ),
        ],
      ],
    );
  }
}
