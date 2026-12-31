import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/content_search_panel.dart';
import 'package:alera_web/src/features/workbench/presentation/file_tree_panel.dart';
import 'package:alera_web/src/features/workbench/presentation/git_changes_panel.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/pull_requests_panel.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

IconData panelIcon(WorkbenchPanel panel) => switch (panel) {
  .explorer => LucideIcons.files,
  .search => LucideIcons.search,
  .sourceControl => LucideIcons.gitBranch,
  .pullRequests => LucideIcons.gitPullRequest,
};

/// The panels this Host can fill.
List<WorkbenchPanel> availablePanels(MobileRuntimeClient? client) => [
  .explorer,
  if (client?.supportsWorkspaceContentCursor ?? false) .search,
  .sourceControl,
  if (client?.supportsWorkspaceGitHostedReview ?? false) .pullRequests,
];

/// Files, search and Source Control of the selected workspace, chosen with
/// the icons at the top.
class const WorkspaceSidePanel({
  super.key,
  required final String runtimeId,
  required final MobileRuntimeClient? client,
  required final WorkspaceSummary workspace,
  required final WorkbenchPanel panel,
  required final ValueChanged<WorkbenchPanel> onPanel,

  /// Null where the panel is a drawer.
  required final VoidCallback? onCollapse,
  required final ValueChanged<WorkbenchDocument> onOpen,
  required final ValueChanged<Uri> onOpenLink,
}) extends StatefulWidget {
  @override
  State<WorkspaceSidePanel> createState() => _WorkspaceSidePanelState();
}

class _WorkspaceSidePanelState extends State<WorkspaceSidePanel> {
  /// Panels are built when first shown, then kept with their state.
  final _visited = <WorkbenchPanel>{};

  @override
  Widget build(BuildContext context) {
    final panels = availablePanels(widget.client);
    final shown = panels.contains(widget.panel)
        ? widget.panel
        : WorkbenchPanel.sourceControl;
    _visited.add(shown);
    return Material(
      color: AleraTokens.surfaceVariant,
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          Container(
            height: AleraWebTokens.headerHeight,
            padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space6),
            child: Row(
              spacing: AleraTokens.space4,
              children: [
                for (final panel in panels)
                  IconAction(
                    tooltip: panel.label,
                    icon: panelIcon(panel),
                    selected: panel == shown,
                    onPressed: () => widget.onPanel(panel),
                  ),
                // A phone has no tooltips to tell what the icons are.
                Expanded(
                  child: isPhoneSized(MediaQuery.sizeOf(context))
                      ? Padding(
                          padding: const EdgeInsets.only(
                            left: AleraTokens.space8,
                          ),
                          child: Tr(
                            shown.label,
                            maxLines: 1,
                            overflow: .ellipsis,
                            style: Theme.of(context).textTheme.titleSmall,
                          ),
                        )
                      : const SizedBox.shrink(),
                ),
                if (widget.onCollapse != null)
                  IconAction(
                    tooltip: 'Collapse Side Panel',
                    icon: LucideIcons.chevronsRight,
                    onPressed: widget.onCollapse,
                  ),
              ],
            ),
          ),
          const Divider(height: 1, color: AleraTokens.borderSubtle),
          Expanded(
            child: IndexedStack(
              index: panels.indexOf(shown),
              sizing: .expand,
              children: [
                for (final panel in panels)
                  _visited.contains(panel)
                      ? ExcludeFocus(
                          excluding: panel != shown,
                          child: TickerMode(
                            enabled: panel == shown,
                            child: _panel(panel),
                          ),
                        )
                      : const SizedBox.shrink(),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _panel(WorkbenchPanel panel) {
    final runtimeId = widget.runtimeId;
    final workspace = widget.workspace;
    final onOpen = widget.onOpen;
    return switch (panel) {
      .explorer => FileTreePanel(
        runtimeId: runtimeId,
        workspaceId: workspace.id,
        onOpen: onOpen,
      ),
      .search => ContentSearchPanel(
        shown: widget.panel == panel,
        runtimeId: runtimeId,
        workspaceId: workspace.id,
        onOpen: onOpen,
      ),
      .sourceControl => GitChangesPanel(
        runtimeId: runtimeId,
        workspace: workspace,
        onOpen: onOpen,
      ),
      .pullRequests => PullRequestsPanel(
        runtimeId: runtimeId,
        workspaceId: workspace.id,
        onOpen: onOpen,
        onOpenLink: widget.onOpenLink,
      ),
    };
  }
}

/// What is left of the side panel when it is collapsed.
class const SidePanelRail({
  super.key,
  required final MobileRuntimeClient? client,
  required final VoidCallback onExpand,
  required final ValueChanged<WorkbenchPanel> onPanel,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    width: AleraWebTokens.railWidth,
    decoration: const BoxDecoration(
      color: AleraTokens.surface,
      border: Border(left: BorderSide(color: AleraTokens.borderSubtle)),
    ),
    child: Column(
      children: [
        SizedBox(
          height: AleraWebTokens.headerHeight,
          child: Center(
            child: IconAction(
              tooltip: 'Expand Side Panel',
              icon: LucideIcons.chevronsLeft,
              onPressed: onExpand,
            ),
          ),
        ),
        const Divider(height: 1, color: AleraTokens.borderSubtle),
        const SizedBox(height: AleraTokens.space4),
        for (final panel in availablePanels(client))
          Padding(
            padding: const EdgeInsets.symmetric(vertical: AleraTokens.space6),
            child: IconAction(
              tooltip: panel.label,
              icon: panelIcon(panel),
              onPressed: () => onPanel(panel),
            ),
          ),
      ],
    ),
  );
}
