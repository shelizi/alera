part of 'workspace_git_history_surface.dart';

/// The refs of a commit and its subject on one line. Refs that would cover
/// the author and the time are counted instead and listed on request.
class const _CommitRefsAndSubject({
  required final GitHistoryItem item,
  required final bool isHead,
  required final Set<String> favoriteBranches,
  required final ValueChanged<String> onToggleFavorite,
  required final void Function(GitHistoryItemRef itemRef, Offset position)?
  onOpenRefActions,
}) extends StatelessWidget {
  static const double _badgeMinWidth = 72;
  static const double _badgeMaxWidth = 160;
  static const double _moreWidth = 32;
  static const double _subjectMinWidth = 120;

  ({int visible, double badgeWidth}) _budget(double width, int count) {
    for (var visible = count; visible > 0; visible--) {
      var room = width - _subjectMinWidth - visible * AleraTokens.space4;
      if (count > visible) room -= _moreWidth + AleraTokens.space4;
      final each = room / visible;
      if (each >= _badgeMinWidth) {
        return (visible: visible, badgeWidth: math.min(each, _badgeMaxWidth));
      }
    }
    // Keep one ref readable where the subject has to give way.
    final alone = width - _moreWidth - AleraTokens.space4 * 2;
    return count > 0 && alone >= _badgeMinWidth
        ? (visible: 1, badgeWidth: _badgeMinWidth)
        : (visible: 0, badgeWidth: 0);
  }

  /// The checked out ref leads, then favorites, so they are the last ones to
  /// be folded away.
  List<GitHistoryItemRef> get _ordered {
    int rank(GitHistoryItemRef itemRef) =>
        isHead && itemRef.color == gitHistoryRefColor
        ? 0
        : favoriteBranches.contains(itemRef.name)
        ? 1
        : 2;
    return <GitHistoryItemRef>[
      for (var wanted = 0; wanted < 3; wanted++)
        ...item.references.where((itemRef) => rank(itemRef) == wanted),
    ];
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final subject = Text(
      item.subject,
      maxLines: 1,
      overflow: .ellipsis,
      style: theme.textTheme.bodySmall?.copyWith(color: AleraTokens.foreground),
    );
    if (item.references.isEmpty) {
      return Align(alignment: .centerLeft, child: subject);
    }
    return LayoutBuilder(
      builder: (context, constraints) {
        final refs = _ordered;
        final budget = _budget(constraints.maxWidth, refs.length);
        final hidden = refs.sublist(budget.visible);
        return Row(
          children: <Widget>[
            for (final itemRef in refs.take(budget.visible)) ...<Widget>[
              ConstrainedBox(
                constraints: BoxConstraints(maxWidth: budget.badgeWidth),
                child: GitRefBadge(
                  itemRef: itemRef,
                  isFavorite: favoriteBranches.contains(itemRef.name),
                  onToggleFavorite:
                      _WorkspaceGitHistoryMergedFilters._isBranchRef(itemRef)
                      ? () => onToggleFavorite(itemRef.name)
                      : null,
                  isCurrent: isHead && itemRef.color == gitHistoryRefColor,
                  onOpenActions: onOpenRefActions == null
                      ? null
                      : (position) => onOpenRefActions!(itemRef, position),
                ),
              ),
              const SizedBox(width: AleraTokens.space4),
            ],
            if (hidden.isNotEmpty) ...<Widget>[
              _HiddenRefs(refs: hidden, onOpenRefActions: onOpenRefActions),
              const SizedBox(width: AleraTokens.space4),
            ],
            Expanded(child: subject),
          ],
        );
      },
    );
  }
}

class const _HiddenRefs({
  required final List<GitHistoryItemRef> refs,
  required final void Function(GitHistoryItemRef itemRef, Offset position)?
  onOpenRefActions,
}) extends StatelessWidget {
  Future<void> _choose(BuildContext context, Offset position) async {
    final overlay =
        Overlay.of(context).context.findRenderObject()! as RenderBox;
    final chosen = await showMenu<GitHistoryItemRef>(
      context: context,
      position: RelativeRect.fromRect(
        position & Size.zero,
        Offset.zero & overlay.size,
      ),
      items: <PopupMenuEntry<GitHistoryItemRef>>[
        for (final itemRef in refs)
          AleraDropdownEntry<GitHistoryItemRef>(
            value: itemRef,
            label: itemRef.name,
            localizeLabel: false,
          ),
      ],
    );
    if (chosen != null && context.mounted) onOpenRefActions!(chosen, position);
  }

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: refs.map((itemRef) => itemRef.name).join('\n'),
      child: GestureDetector(
        key: const ValueKey<String>('git-history-hidden-refs'),
        behavior: .opaque,
        onTapUp: onOpenRefActions == null
            ? null
            : (details) => unawaited(_choose(context, details.globalPosition)),
        child: SizedBox(
          width: _CommitRefsAndSubject._moreWidth,
          child: Text(
            '+${refs.length}',
            maxLines: 1,
            textAlign: .center,
            style: Theme.of(context).textTheme.labelSmall
                ?.copyWith(color: AleraTokens.foregroundMuted),
          ),
        ),
      ),
    );
  }
}
