import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/hover_builder.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_prefs.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The projects as initials, in the rail while the sidebar is collapsed.
class const CollapsedProjects({
  super.key,
  required final String runtimeId,
  required final String? activeProjectId,

  /// Shows the sidebar, where the chosen project is then open.
  required final VoidCallback onExpand,

  /// Null with a Host that cannot add one.
  required final VoidCallback? onAdd,
}) extends ConsumerWidget {
  void _open(WidgetRef ref, String projectId) {
    onExpand();
    final prefs = sidebarPrefsProvider(runtimeId);
    if (!ref.read(prefs).collapsedProjectIds.contains(projectId)) return;
    unawaited(
      ref
          .read(prefs.notifier)
          .change(
            (prefs) => prefs.copyWith(
              collapsedProjectIds: {...prefs.collapsedProjectIds}
                ..remove(projectId),
            ),
          ),
    );
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final projects =
        ref.watch(hostCatalogProvider(runtimeId)).value?.projects ?? const [];
    return Column(
      children: [
        for (final project in projects)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: AleraTokens.space4),
            child: Tooltip(
              message: project.name,
              child: HoverBuilder(
                builder: (context, hovered) =>
                    _initial(context, ref, project, hovered: hovered),
              ),
            ),
          ),
        if (onAdd != null)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: AleraTokens.space4),
            child: DecoratedBox(
              decoration: BoxDecoration(
                borderRadius: .circular(AleraTokens.radiusMd),
                border: .all(color: AleraTokens.borderSubtle),
              ),
              child: IconAction(
                tooltip: 'Add Project',
                icon: LucideIcons.folderPlus,
                iconSize: AleraWebTokens.iconMd,
                onPressed: onAdd,
              ),
            ),
          ),
      ],
    );
  }

  Widget _initial(
    BuildContext context,
    WidgetRef ref,
    ProjectSummary project, {
    required bool hovered,
  }) {
    final active = project.id == activeProjectId;
    return InkWell(
      onTap: () => _open(ref, project.id),
      borderRadius: .circular(AleraTokens.radiusMd),
      child: AnimatedContainer(
        duration: AleraTokens.durationFast,
        width: AleraTokens.space32,
        height: AleraTokens.space32,
        alignment: .center,
        decoration: BoxDecoration(
          color: active
              ? AleraTokens.surfaceElevated
              : hovered
              ? AleraTokens.surfaceVariant
              : Colors.transparent,
          borderRadius: .circular(AleraTokens.radiusMd),
          border: .all(
            color: active ? AleraTokens.border : AleraTokens.borderSubtle,
          ),
        ),
        child: Text(
          project.name.isEmpty
              ? '?'
              : project.name.characters.first.toUpperCase(),
          style: Theme.of(context).textTheme.labelLarge?.copyWith(
            color: active || hovered
                ? AleraTokens.foreground
                : AleraTokens.foregroundMuted,
            fontWeight: .w600,
          ),
        ),
      ),
    );
  }
}
