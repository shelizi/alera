import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_content_location.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_search.dart';
import 'package:flutter/material.dart';

/// Virtualized raw-file context, with the exact verified search hit selected.
class MobileWorkspaceContentLocationView extends StatefulWidget {
  const MobileWorkspaceContentLocationView({
    super.key,
    required this.preview,
    required MobileWorkspaceContentHit this.hit,
    required this.openFile,
    this.editSelection,
  }) : reviewLine = null;

  const MobileWorkspaceContentLocationView.reviewLine({
    super.key,
    required this.preview,
    required int this.reviewLine,
    required this.openFile,
    this.editSelection,
  }) : hit = null;

  final MobileWorkspaceTextPreview preview;
  final MobileWorkspaceContentHit? hit;
  final int? reviewLine;
  final VoidCallback openFile;
  final ValueChanged<TextSelection>? editSelection;

  @override
  State<MobileWorkspaceContentLocationView> createState() =>
      _MobileWorkspaceContentLocationViewState();
}

class _MobileWorkspaceContentLocationViewState
    extends State<MobileWorkspaceContentLocationView> {
  late final _index = MobileWorkspaceLineIndex(widget.preview.text);
  late final _selection = switch (widget.hit) {
    final hit? => locateMobileWorkspaceContentHit(widget.preview, hit),
    null => locateMobileWorkspaceReviewLine(widget.preview, widget.reviewLine!),
  };
  ScrollController? _scroll;

  @override
  void dispose() {
    _scroll?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final selection = _selection;
    if (selection == null) {
      return Center(
        child: Padding(
          padding: AleraTokens.contentPadding,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              MobileText(
                widget.hit != null
                    ? 'The search result no longer matches the current file. Search again or open the current file.'
                    : 'The review line is unavailable in the current file preview. Open the current file to inspect it.',
                textAlign: TextAlign.center,
              ),
              TextButton(
                onPressed: widget.openFile,
                child: const MobileText('Open current file'),
              ),
            ],
          ),
        ),
      );
    }
    final text = widget.preview.text;
    final hit = widget.hit;
    final line = hit?.line ?? widget.reviewLine!;
    final colors = Theme.of(context).colorScheme;
    final extent =
        44.0 *
        (MediaQuery.textScalerOf(context).scale(14) / 14).clamp(1.0, 3.0);
    _scroll ??= ScrollController(
      initialScrollOffset:
          (line - 3).clamp(0, _index.starts.length - 1) * extent,
    );
    final style = Theme.of(context).textTheme.bodySmall
        ?.copyWith(fontFamily: AleraTokens.monoFontFamily);
    return Column(
      children: [
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
          child: Row(
            children: [
              Expanded(
                child: Text(
                  hit == null
                      ? mobileText(context, 'Current file · Line {line}', {
                          'line': line,
                        })
                      : mobileText(context, 'Line {line} · Column {column}', {
                          'line': hit.line,
                          'column': hit.column,
                        }),
                  key: const ValueKey('located-content-position'),
                ),
              ),
              IconButton(
                tooltip: mobileText(context, 'Open full file'),
                onPressed: widget.openFile,
                icon: const Icon(Icons.description_outlined),
              ),
              if (widget.editSelection != null)
                IconButton(
                  tooltip: hit == null
                      ? mobileText(context, 'Edit at review line')
                      : mobileText(context, 'Edit at match'),
                  onPressed: () => widget.editSelection!(selection),
                  icon: const Icon(Icons.edit_outlined),
                ),
            ],
          ),
        ),
        if (hit == null)
          const Padding(
            padding: EdgeInsets.symmetric(horizontal: 12, vertical: 4),
            child: MobileText(
              'Review line in the current working file; content may differ from the PR revision.',
            ),
          ),
        const Divider(height: 1),
        Expanded(
          child: ListView.builder(
            controller: _scroll,
            itemExtent: extent,
            itemCount: _index.starts.length,
            itemBuilder: (context, i) {
              final lineStart = _index.starts[i];
              var lineEnd = i + 1 < _index.starts.length
                  ? _index.starts[i + 1] - 1
                  : text.length;
              if (lineEnd > lineStart && text.codeUnitAt(lineEnd - 1) == 13) {
                lineEnd--;
              }
              final active = i + 1 == line;
              final spans = <TextSpan>[];
              if (active && hit != null) {
                final excerpt = mobileWorkspaceTextExcerpt(
                  text,
                  MobileWorkspaceTextHit(
                    start: selection.start,
                    end: selection.end,
                    lineStart: lineStart,
                    lineEnd: lineEnd,
                    lineNumber: hit.line,
                  ),
                  contextLength: 12,
                );
                spans.addAll([
                  TextSpan(
                    text:
                        '${excerpt.leadingOmitted ? '…' : ''}${excerpt.before}',
                  ),
                  TextSpan(
                    text: excerpt.matched,
                    style: TextStyle(
                      color: colors.onPrimaryContainer,
                      backgroundColor: colors.primaryContainer,
                      fontWeight: FontWeight.bold,
                    ),
                  ),
                  TextSpan(
                    text:
                        '${excerpt.after}${excerpt.trailingOmitted ? '…' : ''}',
                  ),
                ]);
              } else {
                var end = (lineStart + 192).clamp(lineStart, lineEnd);
                if (end < lineEnd &&
                    end > lineStart &&
                    text.codeUnitAt(end - 1) >= 0xd800 &&
                    text.codeUnitAt(end - 1) <= 0xdbff) {
                  end--;
                }
                spans.add(
                  TextSpan(
                    text:
                        '${text.substring(lineStart, end)}${end < lineEnd ? '…' : ''}',
                  ),
                );
              }
              return ColoredBox(
                key: active
                    ? ValueKey(
                        hit == null
                            ? 'workspace-review-located-line'
                            : 'workspace-search-located-line',
                      )
                    : null,
                color: active
                    ? colors.secondaryContainer.withValues(alpha: .5)
                    : Colors.transparent,
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 12),
                  child: Row(
                    children: [
                      SizedBox(
                        width: 60,
                        child: Text(
                          '${i + 1}',
                          textAlign: TextAlign.right,
                          maxLines: 1,
                          style: style?.copyWith(
                            color: colors.onSurfaceVariant,
                          ),
                        ),
                      ),
                      const SizedBox(width: 12),
                      Expanded(
                        child: Text.rich(
                          TextSpan(children: spans),
                          style: style,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                    ],
                  ),
                ),
              );
            },
          ),
        ),
      ],
    );
  }
}
