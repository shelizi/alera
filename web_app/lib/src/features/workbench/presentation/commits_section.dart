import 'dart:math' as math;

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/application/workspace_history.dart';
import 'package:alera_web/src/features/workbench/domain/graph_options.dart';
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
      view: headHistory,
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
                  onPressed: () => onOpen(WorkbenchDocument.commitGraph),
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
              onOpen: onOpen,
              run: run,
            ),
          ),
      ],
    );
  }
}
