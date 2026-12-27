import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/date_text.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:flutter/material.dart';

/// The commits that changed one file. Choosing one opens its changes.
class const FileHistoryDialog({
  super.key,
  required final MobileRuntimeClient client,
  required final String workspaceId,
  required final String path,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends StatefulWidget {
  @override
  State<FileHistoryDialog> createState() => _FileHistoryDialogState();
}

class _FileHistoryDialogState extends State<FileHistoryDialog> {
  MobileGitFileHistoryPage? _history;
  bool _busy = false;
  Object? _error;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    setState(() {
      _busy = true;
      _error = null;
    });
    final shown = _history;
    try {
      final page = await widget.client.loadWorkspaceGitFileHistory(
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

  void _open(MobileGitFileHistoryEntry entry) {
    Navigator.of(context).pop();
    widget.onOpen(
      .new(
        path: widget.path,
        commit: entry.commit.id,
        baseCommit: entry.changesAgainst.first,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final history = _history;
    return AlertDialog(
      title: Text(
        context.tr('History of {file}', {'file': widget.path.split('/').last}),
        overflow: .ellipsis,
      ),
      content: SizedBox(
        width: AleraWebTokens.paletteWidth,
        height: AleraWebTokens.paletteHeight,
        child: Column(
          crossAxisAlignment: .stretch,
          children: [
            SizedBox(
              height: 1,
              child: _busy ? const LinearProgressIndicator() : null,
            ),
            if (_error case final error?)
              Text(
                errorText(error),
                style: const TextStyle(color: AleraTokens.error),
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
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Tr('Close'),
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
      contentPadding: EdgeInsets.zero,
      title: Text(commit.summary, overflow: .ellipsis),
      subtitle: Text(
        '${commit.id.substring(0, 7)}  ${commit.author}, '
        '${dateTimeText(context, date)}',
        overflow: .ellipsis,
      ),
      onTap: () => _open(entry),
    );
  }
}
