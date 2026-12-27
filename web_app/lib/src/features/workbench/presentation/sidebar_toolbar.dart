import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The title of the list and what can be done with all of it. A null callback
/// turns its button off.
class const SidebarToolbar({
  super.key,
  required final MobileViewPrefs prefs,
  required final int count,
  required final bool allCollapsed,
  required final bool canCreate,
  required final VoidCallback? onBack,
  required final VoidCallback? onForward,
  required final VoidCallback? onViewOptions,
  required final VoidCallback? onCollapseAll,
  required final VoidCallback? onCreate,
}) extends StatelessWidget {
  static const _dot = AleraTokens.space6;

  bool get _customized =>
      prefs.selectedProjectIds.isNotEmpty ||
      prefs.selectedTagIds.isNotEmpty ||
      prefs.workspaceKindFilter != .all ||
      prefs.showActiveWorkspacesOnly ||
      !prefs.showPinnedWorkspacesBelow ||
      prefs.groupBy != .project ||
      prefs.projectSort != .name ||
      prefs.workspaceSort != .name;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    IconAction action(String tooltip, IconData icon, VoidCallback? onPressed) =>
        IconAction(
          tooltip: tooltip,
          icon: icon,
          size: AleraWebTokens.iconButtonSize,
          onPressed: onPressed,
        );
    return Padding(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space12,
        vertical: AleraTokens.space4,
      ),
      child: Row(
        children: [
          Expanded(
            child: Row(
              spacing: AleraTokens.space6,
              children: [
                Flexible(
                  child: Semantics(
                    header: true,
                    child: Tr(
                      switch (prefs.groupBy) {
                        .project => 'Projects',
                        .section => 'Sections',
                        .none => 'Workspaces',
                      },
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: text.labelLarge?.copyWith(
                        color: AleraTokens.foreground,
                        fontWeight: .w600,
                      ),
                    ),
                  ),
                ),
                Text(
                  '$count',
                  style: text.labelSmall?.copyWith(
                    color: AleraTokens.foregroundFaint,
                    fontWeight: .w500,
                  ),
                ),
              ],
            ),
          ),
          action('Go Back', LucideIcons.arrowLeft, onBack),
          action('Go Forward', LucideIcons.arrowRight, onForward),
          const SizedBox(width: AleraTokens.space2),
          Stack(
            children: [
              action(
                'View Options',
                LucideIcons.slidersHorizontal,
                onViewOptions,
              ),
              if (_customized)
                const Positioned(
                  right: _dot,
                  top: _dot,
                  child: IgnorePointer(
                    child: SizedBox.square(
                      dimension: _dot,
                      child: DecoratedBox(
                        decoration: BoxDecoration(
                          color: AleraTokens.accent,
                          shape: .circle,
                        ),
                      ),
                    ),
                  ),
                ),
            ],
          ),
          const SizedBox(width: AleraTokens.space2),
          action(
            allCollapsed ? 'Expand All' : 'Collapse All',
            allCollapsed
                ? LucideIcons.chevronsUpDown
                : LucideIcons.chevronsDownUp,
            onCollapseAll,
          ),
          const SizedBox(width: AleraTokens.space2),
          action(
            canCreate ? 'New Workspace' : 'Add a Git Project First',
            LucideIcons.plus,
            onCreate,
          ),
        ],
      ),
    );
  }
}
