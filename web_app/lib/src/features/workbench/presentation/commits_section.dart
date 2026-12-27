import 'dart:async';
import 'dart:math' as math;

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/application/workspace_history.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/commit_list.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/resize_handle.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The commits below the changes, as on the desktop: closed until they are
/// wanted, and as high as the user drags them.
class const CommitsSection({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final ValueChanged<WorkbenchDocument> onOpen,
  required final Future<void> Function(Future<String?> Function() change) run,

  /// What there is to share between this and the changes above.
  required final double available,
}) extends ConsumerWidget {
  /// What the changes above keep.
  static const _changesMinHeight = 80.0;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final (open, height) = ref.watch(
      workbenchLayoutControllerProvider.select(
        (layout) => (layout.commitsOpen, layout.commitsHeight),
      ),
    );
    final layout = ref.read(workbenchLayoutControllerProvider.notifier);
    final provider = workspaceHistoryProvider(
      runtimeId,
      workspaceId,
      allBranches: false,
    );
    final history = open ? ref.watch(provider) : null;
    final shown = math.max<double>(
      0,
      math.min(height, available - AleraTokens.space32 - _changesMinHeight),
    );
    final label = Theme.of(context).textTheme.labelSmall
        ?.copyWith(color: AleraTokens.foregroundMuted, fontWeight: .w600);
    return Column(
      crossAxisAlignment: .stretch,
      mainAxisSize: .min,
      children: [
        if (open)
          ResizeHandle(
            vertical: false,
            onDrag: (moved) => layout.resizeCommits(shown - moved),
            onDone: layout.saveWidths,
          )
        else
          const Divider(height: 1, color: AleraTokens.borderSubtle),
        InkWell(
          onTap: () => layout.showCommits(open: !open),
          child: SizedBox(
            height: AleraTokens.space32,
            child: Row(
              children: [
                const SizedBox(width: AleraTokens.space8),
                Icon(
                  open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                  size: AleraWebTokens.iconMd,
                  color: AleraTokens.foregroundMuted,
                ),
                const SizedBox(width: AleraTokens.space4),
                Tr('Commits', style: label),
                if (history?.value case final value?) ...[
                  const SizedBox(width: AleraTokens.space6),
                  Text(
                    '${value.commits.length}'
                    '${value.nextCursor == null ? '' : '+'}',
                    style: label,
                  ),
                ],
                const Spacer(),
                if (open)
                  IconAction(
                    tooltip: 'Refresh Commits',
                    icon: LucideIcons.refreshCw,
                    size: AleraWebTokens.stripButtonSize,
                    iconSize: AleraWebTokens.iconMd,
                    onPressed: () => ref.invalidate(provider),
                  ),
                IconAction(
                  tooltip: 'Open Commit Graph',
                  icon: LucideIcons.gitGraph,
                  size: AleraWebTokens.stripButtonSize,
                  iconSize: AleraWebTokens.iconMd,
                  onPressed: () => unawaited(_showGraph(context)),
                ),
                const SizedBox(width: AleraTokens.space4),
              ],
            ),
          ),
        ),
        if (open)
          SizedBox(
            height: shown,
            child: CommitList(
              runtimeId: runtimeId,
              workspaceId: workspaceId,
              allBranches: false,
              onOpen: onOpen,
              run: run,
            ),
          ),
      ],
    );
  }

  Future<void> _showGraph(BuildContext context) => showDialog<void>(
    context: context,
    builder: (_) => _CommitGraph(
      runtimeId: runtimeId,
      workspaceId: workspaceId,
      onOpen: onOpen,
      run: run,
    ),
  );
}

/// The commits of all branches with room for the whole graph.
class const _CommitGraph({
  required final String runtimeId,
  required final String workspaceId,
  required final ValueChanged<WorkbenchDocument> onOpen,
  required final Future<void> Function(Future<String?> Function() change) run,
}) extends StatefulWidget {
  @override
  State<_CommitGraph> createState() => _CommitGraphState();
}

class _CommitGraphState extends State<_CommitGraph> {
  static const _maxWidth = 1100.0;
  static const _wideFrom = 640.0;

  bool _allBranches = true;

  @override
  Widget build(BuildContext context) => Dialog(
    clipBehavior: .antiAlias,
    child: ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: _maxWidth),
      child: LayoutBuilder(
        builder: (context, box) => Column(
          children: [
            Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space12,
              ),
              child: SizedBox(
                height: AleraWebTokens.headerHeight,
                child: Row(
                  spacing: AleraTokens.space8,
                  children: [
                    Expanded(
                      child: Tr(
                        'Commit Graph',
                        overflow: .ellipsis,
                        style: Theme.of(context).textTheme.titleSmall,
                      ),
                    ),
                    for (final (label, all) in const [
                      ('This Branch', false),
                      ('All Branches', true),
                    ])
                      ChoiceChip(
                        label: Tr(label),
                        showCheckmark: false,
                        selected: _allBranches == all,
                        onSelected: (_) => setState(() => _allBranches = all),
                      ),
                    IconAction(
                      tooltip: 'Close',
                      icon: LucideIcons.x,
                      onPressed: () => Navigator.of(context).pop(),
                    ),
                  ],
                ),
              ),
            ),
            const Divider(height: 1, color: AleraTokens.borderSubtle),
            Expanded(
              child: CommitList(
                key: ValueKey(_allBranches),
                runtimeId: widget.runtimeId,
                workspaceId: widget.workspaceId,
                allBranches: _allBranches,
                wide: box.maxWidth >= _wideFrom,
                run: widget.run,
                onOpen: (document) {
                  Navigator.of(context).pop();
                  widget.onOpen(document);
                },
              ),
            ),
          ],
        ),
      ),
    ),
  );
}
