import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_changed_files.dart';
import 'management_localizations.dart';
import 'management_tool_detail_view.dart';

/// What was opened and loaded, so scrolling away and back moves nothing.
class ManagementRoomDiffs {
  final open = <String>{};
  final loaded = <String, ManagementToolDetail>{};
}

/// The files that the work behind a report changed.
class ManagementRoomChangesCard extends StatefulWidget {
  const ManagementRoomChangesCard({
    super.key,
    required this.messageId,
    required this.changes,
    required this.diffs,
    required this.touch,
    required this.load,
  });
  final String messageId;
  final ManagementRoomChanges changes;
  final ManagementRoomDiffs diffs;
  final bool touch;
  final Future<ManagementToolDetail> Function(ManagementFileChange file) load;

  @override
  State<ManagementRoomChangesCard> createState() =>
      _ManagementRoomChangesCardState();
}

class _ManagementRoomChangesCardState extends State<ManagementRoomChangesCard> {
  Set<String> get _open => widget.diffs.open;
  Map<String, ManagementToolDetail> get _loaded => widget.diffs.loaded;
  String _key(String path) => '${widget.messageId}:$path';

  Future<ManagementToolDetail> _load(ManagementFileChange file) async {
    final detail = await widget.load(file);
    if (_loaded.length >= 64) _loaded.remove(_loaded.keys.first);
    _loaded[_key(file.path)] = detail;
    if (mounted) setState(() {});
    return detail;
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ManagementChangedFilesCard(
          files: [
            for (final file in widget.changes.files)
              (file: file, calls: const []),
          ],
          touch: widget.touch,
          isOpen: (path) => _open.contains(_key(path)),
          onToggle: (path) => setState(() {
            if (!_open.remove(_key(path))) _open.add(_key(path));
          }),
          details: (item) => [
            ManagementToolDetailView(
              key: ValueKey('room-change-${_key(item.file.path)}'),
              load: () => _load(item.file),
              updates: 0,
              initial: _loaded[_key(item.file.path)],
              path: item.file.path,
              fallback: const ManagementText(
                'The difference could not be loaded.',
              ),
            ),
            if (_loaded[_key(item.file.path)]?.truncated ?? false)
              ManagementText('The rest is too long to show.', style: muted),
          ],
        ),
        if (widget.changes.more > 0 || widget.changes.shared)
          const SizedBox(height: 4),
        if (widget.changes.more > 0)
          ManagementText(
            '{count} more files are not listed.',
            values: {'count': widget.changes.more},
            style: muted,
          ),
        if (widget.changes.shared)
          ManagementText(
            'Another Agent worked in the same worktree, so some changes may not be from this one.',
            style: muted,
          ),
      ],
    );
  }
}

/// The difference of [file] as its card draws it.
ManagementToolDetail managementChangeDetail(
  ManagementFileChange file,
  String patch,
  bool truncated,
) {
  // The lines before the first part name the file, which its card does too.
  final start = RegExp('^@@', multiLine: true).firstMatch(patch)?.start;
  return ManagementToolDetail(
    truncated: truncated,
    diffs: [(file: file, patch: patch.substring(start ?? 0))],
  );
}
