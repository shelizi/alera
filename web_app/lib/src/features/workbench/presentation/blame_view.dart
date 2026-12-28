import 'dart:async';
import 'dart:math' as math;

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/date_text.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/diff_line_text.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The lines of a file, each beside the commit that last changed it. Choosing
/// a commit opens what it changed in the file.
class const BlameView({
  super.key,
  required final String runtimeId,
  required final MobileGitBlamePage blame,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerWidget {
  static const _rowHeight = 20.0;
  static const _commitWidth = 260.0;

  /// The code keeps at least the other half of a phone.
  static const _commitShare = 0.45;

  Future<void> _open(
    BuildContext context,
    WidgetRef ref,
    MobileGitBlameLine line,
  ) async {
    try {
      final client = await ref.read(hostConnectionProvider(runtimeId).future);
      final entry = await client.loadWorkspaceGitBlameCommit(blame, line);
      if (!context.mounted) return;
      onOpen(
        .new(
          path: line.originPath!,
          commit: entry.commit.id,
          baseCommit: entry.changesAgainst.first,
        ),
      );
    } on Object catch (error) {
      if (context.mounted) showError(context, error);
    }
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    if (blame.lines.isEmpty) {
      return AleraEmptyState(message: context.tr('This file is empty.'));
    }
    final digit =
        (TextPainter(
          text: const TextSpan(text: '0000000000', style: DiffLineText.style),
          textDirection: .ltr,
        )..layout()).width /
        10;
    final gutter = '${blame.totalLines}'.length * digit + AleraTokens.space16;
    final longest = blame.lines.fold(
      0,
      (most, line) => math.max(most, DiffLineText.columns(line.text)),
    );
    return LayoutBuilder(
      builder: (context, box) {
        final commits = math.min(_commitWidth, box.maxWidth * _commitShare);
        final width = commits + gutter + longest * digit + AleraTokens.space24;
        return SelectionArea(
          child: SingleChildScrollView(
            scrollDirection: .horizontal,
            child: SizedBox(
              width: math.max(box.maxWidth, width),
              child: ListView.builder(
                itemExtent: _rowHeight,
                itemCount: blame.lines.length,
                itemBuilder: (_, index) => Row(
                  children: [
                    SelectionContainer.disabled(
                      child: SizedBox(
                        width: commits,
                        child: _commit(context, ref, index),
                      ),
                    ),
                    SelectionContainer.disabled(
                      child: Container(
                        width: gutter,
                        padding: const EdgeInsets.only(
                          right: AleraTokens.space8,
                        ),
                        child: Text(
                          '${blame.lines[index].line}',
                          textAlign: .right,
                          style: DiffLineText.style.copyWith(
                            color: AleraTokens.foregroundFaint,
                          ),
                        ),
                      ),
                    ),
                    Expanded(
                      child: Text(
                        '${blame.lines[index].text.replaceAll('\t', '    ')}'
                        '${blame.lines[index].textTruncated ? '...' : ''}',
                        softWrap: false,
                        style: DiffLineText.style,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        );
      },
    );
  }

  /// Only the first of several lines of the same commit names it.
  Widget _commit(BuildContext context, WidgetRef ref, int index) {
    final line = blame.lines[index];
    if (index > 0 && blame.lines[index - 1].commitId == line.commitId) {
      return const SizedBox.shrink();
    }
    final style = Theme.of(context).textTheme.labelSmall
        ?.copyWith(color: AleraTokens.foregroundMuted);
    final id = line.commitId;
    if (id == null) {
      return Padding(
        padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
        child: Tr('Not Committed', style: style),
      );
    }
    final date = dateTimeText(
      context,
      DateTime.fromMillisecondsSinceEpoch(line.timestamp! * 1000),
    );
    return Tooltip(
      message: '${line.summary}\n${line.author}, $date',
      child: InkWell(
        onTap: line.canOpenCommit
            ? () => unawaited(_open(context, ref, line))
            : null,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
          child: Row(
            spacing: AleraTokens.space8,
            children: [
              Text(
                id.substring(0, 7),
                style: style?.copyWith(
                  color: AleraTokens.accent,
                  fontFamily: AleraTokens.monoFontFamily,
                ),
              ),
              Expanded(
                child: Text(
                  '${line.author}  ${line.summary}',
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: style,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
