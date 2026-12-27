import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/date_text.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The branches at each commit.
Map<String, List<MobileWorkspaceGitRef>> refsByCommit(
  Iterable<MobileWorkspaceGitRef> refs,
) {
  final result = <String, List<MobileWorkspaceGitRef>>{};
  for (final ref in refs) {
    result.putIfAbsent(ref.commitId, () => []).add(ref);
  }
  return result;
}

String commitTime(BuildContext context, MobileWorkspaceGitCommit commit) =>
    dateTimeText(context, .fromMillisecondsSinceEpoch(commit.timestamp * 1000));

/// One commit with its part of the graph.
class const CommitRow({
  super.key,
  required final MobileWorkspaceGitCommit commit,
  required final List<MobileWorkspaceGitRef> refs,

  /// Null when the graph cannot be drawn.
  required final MobileGitGraphRow? graph,

  /// How many lanes of the graph have room.
  required final int lanes,
  required final VoidCallback onTap,

  /// Called with where a menu belongs.
  required final ValueChanged<Offset> onMenu,

  /// Whether the files are shown below it. Null when a click does not do that.
  final bool? open,

  /// Whether this commit is checked out.
  final bool head = false,

  /// Whether the author and the date fit beside the subject.
  final bool wide = false,
}) extends StatelessWidget {
  static const height = 28.0;
  static const maxLanes = 6;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final muted = text.labelSmall?.copyWith(color: AleraTokens.foregroundMuted);
    return InkWell(
      onTap: onTap,
      onLongPress: () {
        final box = context.findRenderObject()! as RenderBox;
        onMenu(box.localToGlobal(.zero));
      },
      onSecondaryTapDown: (tap) => onMenu(tap.globalPosition),
      child: Container(
        height: height,
        color: open ?? false
            ? AleraTokens.accentSubtle
            : head
            ? AleraTokens.accent.withValues(alpha: .08)
            : null,
        foregroundDecoration: head
            ? const BoxDecoration(
                border: Border(
                  left: BorderSide(color: AleraTokens.accent, width: 3),
                ),
              )
            : null,
        padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
        child: Row(
          spacing: AleraTokens.space6,
          children: [
            if (graph case final graph?)
              SizedBox(
                width: MobileGitGraphGutter.laneWidth * lanes,
                height: height,
                child: MobileGitGraphGutter(
                  row: graph,
                  firstLane: 0,
                  visibleLanes: lanes,
                ),
              ),
            if (open case final open?)
              Icon(
                open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                size: AleraTokens.iconSm,
                color: AleraTokens.foregroundFaint,
              ),
            for (final ref in refs.take(wide ? 4 : 2)) _ref(ref, muted),
            Expanded(
              child: Tooltip(
                message:
                    '${commit.summary}\n${commit.author}, '
                    '${commit.id.substring(0, 7)}',
                child: Text(
                  commit.summary,
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: text.bodySmall,
                ),
              ),
            ),
            if (wide) ...[
              Text(commit.author, style: muted),
              Text(commitTime(context, commit), style: muted),
              Text(commit.id.substring(0, 7), style: AleraTokens.monoStyle),
            ],
          ],
        ),
      ),
    );
  }

  Widget _ref(MobileWorkspaceGitRef ref, TextStyle? style) => Container(
    constraints: const BoxConstraints(
      maxWidth: AleraTokens.tabTitleMaxWidthTerminal,
    ),
    padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space4),
    decoration: BoxDecoration(
      color: AleraTokens.surfaceElevated,
      borderRadius: .circular(AleraTokens.radiusSm),
      border: Border.all(
        color: ref.remote ? AleraTokens.border : AleraTokens.foregroundFaint,
      ),
    ),
    child: Tooltip(
      message: ref.name,
      child: Text(ref.name, maxLines: 1, overflow: .ellipsis, style: style),
    ),
  );
}
