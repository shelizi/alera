import 'dart:convert';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Read-only text or changes of one workspace file.
class const DocumentPane({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final WorkbenchDocument document,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final area = document.area;
    final changes = workspaceFileChangesProvider(
      runtimeId,
      workspaceId,
      document,
    );
    final text = workspaceFileTextProvider(
      runtimeId,
      workspaceId,
      document.path,
    );
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Padding(
          padding: const EdgeInsets.only(left: AleraTokens.space12),
          child: Row(
            children: [
              Expanded(
                child: Text(
                  area == null
                      ? document.path
                      : '${document.path} (${area.label})',
                  overflow: .ellipsis,
                ),
              ),
              IconButton(
                tooltip: 'Refresh File',
                onPressed: () => area == null
                    ? ref.invalidate(text)
                    : ref.invalidate(changes),
                icon: const Icon(
                  LucideIcons.refreshCw,
                  size: AleraTokens.space16,
                ),
              ),
            ],
          ),
        ),
        const Divider(height: 1),
        Expanded(
          child: area == null
              ? _content(ref.watch(text), _text)
              : _content(
                  ref.watch(changes),
                  (diff) => MobileGitPatchView(
                    patch: diff.patch,
                    truncated: diff.truncated,
                  ),
                ),
        ),
      ],
    );
  }

  Widget _content<T>(AsyncValue<T> value, Widget Function(T value) build) =>
      switch (value) {
        AsyncValue(isLoading: true) => const Center(
          child: CircularProgressIndicator(),
        ),
        AsyncValue(error: final error?) => AleraEmptyState(message: '$error'),
        AsyncValue(value: final value?) => build(value),
        _ => const SizedBox.shrink(),
      };

  Widget _text(MobileWorkspaceTextPreview preview) => !preview.isText
      ? const AleraEmptyState(message: 'Only text files can be shown here.')
      : _TextLines(preview: preview);
}

class const _TextLines({required final MobileWorkspaceTextPreview preview})
    extends StatefulWidget {
  @override
  State<_TextLines> createState() => _TextLinesState();
}

class _TextLinesState extends State<_TextLines> {
  static const _gutterWidth = 56.0;
  // Laying out one enormous line, as in minified files, would freeze the page.
  static const _maxLineLength = 5000;

  late final _lines = const LineSplitter().convert(widget.preview.text);

  @override
  Widget build(BuildContext context) {
    final gutter = AleraTokens.monoStyle.copyWith(
      color: AleraTokens.foregroundFaint,
    );
    return Column(
      children: [
        if (widget.preview.truncated)
          const Padding(
            padding: EdgeInsets.all(AleraTokens.space8),
            child: Text('Only the beginning of this large file is shown.'),
          ),
        Expanded(
          child: SelectionArea(
            child: ListView.builder(
              padding: const EdgeInsets.symmetric(vertical: AleraTokens.space8),
              itemCount: _lines.length,
              itemBuilder: (_, index) {
                final line = _lines[index];
                return Row(
                  crossAxisAlignment: .start,
                  children: [
                    SizedBox(
                      width: _gutterWidth,
                      child: SelectionContainer.disabled(
                        child: Text(
                          '${index + 1}',
                          style: gutter,
                          textAlign: .right,
                        ),
                      ),
                    ),
                    const SizedBox(width: AleraTokens.space12),
                    Expanded(
                      child: Text(
                        line.length > _maxLineLength
                            ? '${line.substring(0, _maxLineLength)}...'
                            : line,
                        style: AleraTokens.monoStyle,
                      ),
                    ),
                  ],
                );
              },
            ),
          ),
        ),
      ],
    );
  }
}
