import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/date_text.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/history_bar.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The commits that changed one file. Choosing one opens its changes.
class const FileHistoryPane({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final String path,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<FileHistoryPane> createState() => _FileHistoryPaneState();
}

class _FileHistoryPaneState extends ConsumerState<FileHistoryPane> {
  MobileGitFileHistoryPage? _history;
  bool _busy = false;
  Object? _error;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  /// Reads the next page, or the first one again.
  Future<void> _load({bool again = false}) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    final shown = again ? null : _history;
    try {
      final client = await ref.read(
        hostConnectionProvider(widget.runtimeId).future,
      );
      final page = await client.loadWorkspaceGitFileHistory(
        widget.workspaceId,
        relativePath: widget.path,
        cursor: shown?.nextCursor,
      );
      _history = shown?.append(page) ?? page;
    } on Object catch (error) {
      _error = error;
    }
    if (mounted) setState(() => _busy = false);
  }

  @override
  Widget build(BuildContext context) {
    final history = _history;
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        HistoryBar(
          title: widget.path,
          count: history?.commits.length,
          more: history?.nextCursor != null,
          busy: _busy,
          onRefresh: () => unawaited(_load(again: true)),
        ),
        if (_error case final error?)
          Padding(
            padding: const EdgeInsets.all(AleraTokens.space12),
            child: Tr(
              errorText(error),
              style: const TextStyle(color: AleraTokens.error),
            ),
          ),
        Expanded(
          child: history != null && history.commits.isEmpty
              ? AleraEmptyState(
                  message: context.tr('No commit has changed this file.'),
                )
              : ListView(
                  children: [
                    for (final entry in history?.commits ?? const [])
                      _row(entry),
                    if (history?.nextCursor != null)
                      TextButton(
                        onPressed: _busy ? null : () => unawaited(_load()),
                        child: const Tr('Load More'),
                      ),
                  ],
                ),
        ),
      ],
    );
  }

  Widget _row(MobileGitFileHistoryEntry entry) {
    final commit = entry.commit;
    final date = DateTime.fromMillisecondsSinceEpoch(commit.timestamp * 1000);
    return ListTile(
      key: ValueKey(commit.id),
      dense: true,
      title: Text(commit.summary, overflow: .ellipsis),
      subtitle: Text(
        '${commit.id.substring(0, 7)}  ${commit.author}, '
        '${dateTimeText(context, date)}',
        overflow: .ellipsis,
      ),
      onTap: () => widget.onOpen(
        .new(
          path: widget.path,
          commit: commit.id,
          baseCommit: entry.changesAgainst.first,
        ),
      ),
    );
  }
}
