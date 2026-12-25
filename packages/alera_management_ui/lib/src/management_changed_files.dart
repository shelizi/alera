import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';
import 'management_transcript_line.dart';
import 'management_tool_detail_view.dart';

typedef ManagementChangedFile = ({
  ManagementFileChange file,
  List<ManagementToolCall> calls,
});

/// The files a turn changed, each with the calls that touched it.
List<ManagementChangedFile> managementChangedFiles(
  Iterable<ManagementMessage> messages,
) {
  final files = <String, ManagementChangedFile>{};
  for (final message in messages) {
    final tool = message.tool;
    if (tool == null) continue;
    for (final change in tool.files) {
      final known = files[change.path];
      files[change.path] = (
        file: ManagementFileChange(
          change.path,
          change.added + (known?.file.added ?? 0),
          change.removed + (known?.file.removed ?? 0),
        ),
        calls: [
          ...?known?.calls,
          if (known?.calls.contains(tool) != true) tool,
        ],
      );
    }
  }
  return files.values.toList();
}

/// What a finished turn changed, below its answer.
class ManagementChangedFilesCard extends StatelessWidget {
  const ManagementChangedFilesCard({
    super.key,
    required this.files,
    required this.touch,
    required this.isOpen,
    required this.onToggle,
    this.details,
  });
  final List<ManagementChangedFile> files;
  final bool touch;

  /// By path. An empty path stands for the rest of a long list.
  final bool Function(String path) isOpen;
  final ValueChanged<String> onToggle;

  /// Builds what one call did to [path]. Null when the Host keeps no details.
  final Widget Function(ManagementToolCall call, String path)? details;

  static const _shown = 5;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final muted = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final visible = isOpen('') ? files : files.take(_shown);
    final rest = files.length - visible.length;
    return Container(
      padding: EdgeInsets.all(files.length == 1 ? 4 : 8),
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: theme.colorScheme.outlineVariant),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (files.length > 1)
            Padding(
              padding: const EdgeInsets.fromLTRB(4, 0, 4, 4),
              child: Row(
                children: [
                  Flexible(
                    child: ManagementText(
                      '{count} changed files',
                      values: {'count': files.length},
                      style: muted,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                  const SizedBox(width: 6),
                  ManagementLineCounts(files: [for (final f in files) f.file]),
                ],
              ),
            ),
          for (final item in visible) ...[
            _row(context, item),
            if (details != null && isOpen(item.file.path))
              Padding(
                padding: const EdgeInsets.fromLTRB(4, 4, 4, 2),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final call in item.calls)
                      if (call.id != null) details!(call, item.file.path),
                  ],
                ),
              ),
          ],
          if (rest > 0)
            InkWell(
              onTap: () => onToggle(''),
              borderRadius: BorderRadius.circular(6),
              child: Padding(
                padding: const EdgeInsets.all(4),
                child: ManagementText(
                  'Show {count} More',
                  values: {'count': rest},
                  style: muted,
                ),
              ),
            ),
        ],
      ),
    );
  }

  Widget _row(BuildContext context, ManagementChangedFile item) {
    final theme = Theme.of(context);
    final muted = theme.colorScheme.onSurfaceVariant;
    final path = item.file.path;
    final at = path.lastIndexOf(RegExp(r'[\\/]'));
    final open = isOpen(path);
    return Tooltip(
      message: path,
      waitDuration: const Duration(milliseconds: 600),
      child: Semantics(
        button: details != null,
        expanded: details == null ? null : open,
        child: InkWell(
          onTap: details == null ? null : () => onToggle(path),
          borderRadius: BorderRadius.circular(6),
          child: Container(
            constraints: BoxConstraints(minHeight: touch ? 40 : 24),
            padding: const EdgeInsets.symmetric(horizontal: 4),
            child: Row(
              children: [
                Icon(Icons.insert_drive_file_outlined, size: 14, color: muted),
                const SizedBox(width: 6),
                Expanded(
                  child: Text.rich(
                    TextSpan(
                      text: path.substring(at + 1),
                      children: [
                        if (at > 0)
                          TextSpan(
                            text: '  ${path.substring(0, at)}',
                            style: TextStyle(color: muted),
                          ),
                      ],
                    ),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: managementBody(context).copyWith(fontSize: 12),
                  ),
                ),
                const SizedBox(width: 6),
                ManagementLineCounts(files: [item.file]),
                if (details != null) ...[
                  const SizedBox(width: 4),
                  Icon(
                    open ? Icons.expand_more : Icons.chevron_right,
                    size: 14,
                    color: muted,
                  ),
                ],
              ],
            ),
          ),
        ),
      ),
    );
  }
}
