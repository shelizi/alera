import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/management/presentation/bots_section.dart';
import 'package:alera_web/src/features/workbench/application/agent_activity.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_prefs.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_row.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_rows.dart';
import 'package:alera_web/src/features/workbench/application/sidebar_session.dart';
import 'package:alera_web/src/features/workbench/application/workbench_layout_controller.dart';
import 'package:alera_web/src/features/workbench/presentation/dense_field.dart';
import 'package:alera_web/src/features/workbench/presentation/project_commands.dart';
import 'package:alera_web/src/features/workbench/presentation/sidebar_list.dart';
import 'package:alera_web/src/features/workbench/presentation/sidebar_toolbar.dart';
import 'package:alera_web/src/features/workbench/presentation/sidebar_view_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/workspace_commands.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Projects, their workspaces and the Agents running in them, as in the
/// desktop app.
class const WorkspaceSidebar({
  super.key,
  required final String runtimeId,
  required final String? selectedId,
  required final String? selectedTabId,

  /// Optional widget shown above the Bots section.
  final Widget? header,
  required final ValueChanged<Uri> onOpenLink,

  /// Runs after a Bot was opened, which does not select a workspace.
  required final VoidCallback onChatOpened,

  /// Called with the terminal to show when an Agent was chosen.
  required final void Function(String workspaceId, {String? tabId}) onSelected,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceSidebar> createState() => _WorkspaceSidebarState();
}

class _WorkspaceSidebarState extends ConsumerState<WorkspaceSidebar> {
  /// Listing every key press again would make typing slow with many workspaces.
  static const _searchDelay = Duration(milliseconds: 80);

  late final _search = TextEditingController(
    text: ref.read(sidebarSessionProvider(widget.runtimeId)).query,
  );
  Timer? _searching;

  @override
  void didUpdateWidget(WorkspaceSidebar old) {
    super.didUpdateWidget(old);
    if (old.runtimeId == widget.runtimeId) return;
    _searching?.cancel();
    _search.text = ref.read(sidebarSessionProvider(widget.runtimeId)).query;
  }

  @override
  void dispose() {
    _searching?.cancel();
    _search.dispose();
    super.dispose();
  }

  void _find(String query) {
    _searching?.cancel();
    final session = ref.read(sidebarSessionProvider(widget.runtimeId).notifier);
    if (query.isEmpty) return session.search('');
    _searching = Timer(_searchDelay, () => session.search(query));
  }

  /// Closes every group and Agent list, or opens them when all are closed.
  void _collapseAll(SidebarListing listing, Set<String> expanded) {
    final shown = listing.collapseTargets();
    final collapse = !listing.isCollapsed(shown, expanded);
    final targets = collapse ? shown : listing.collapseTargets(deep: true);
    unawaited(
      ref
          .read(sidebarPrefsProvider(widget.runtimeId).notifier)
          .change(
            (prefs) =>
                withSidebarCollapsed(prefs, targets, collapsed: collapse),
          ),
    );
    ref
        .read(workbenchLayoutControllerProvider.notifier)
        .expandAgents(
          collapse
              ? expanded.difference(targets.workspaces)
              : {...expanded, ...targets.workspaces},
        );
  }

  @override
  Widget build(BuildContext context) {
    final runtimeId = widget.runtimeId;
    final client = ref.watch(hostConnectionProvider(runtimeId)).value;
    final catalog = ref.watch(hostCatalogProvider(runtimeId)).value;
    final commands = client == null || catalog == null
        ? null
        : WorkspaceCommands(
            context: context,
            ref: ref,
            runtimeId: runtimeId,
            client: client,
            catalog: catalog,
            onOpen: widget.onSelected,
            onOpenLink: widget.onOpenLink,
          );
    final projects = commands == null ? null : ProjectCommands(commands);
    return Material(
      color: AleraTokens.surfaceVariant,
      child: LayoutBuilder(
        builder: (context, box) => Column(
          crossAxisAlignment: .stretch,
          children: [
            if (widget.header case final header?) ...[
              SizedBox(height: AleraWebTokens.headerHeight, child: header),
              const Divider(height: 1, color: AleraTokens.borderSubtle),
            ],
            BotsSection(
              runtimeId: runtimeId,
              // The desktop's share, which leaves room for the projects.
              maxListHeight: (box.maxHeight * 0.32 - 34).clamp(0, 240),
              onOpened: widget.onChatOpened,
            ),
            if (commands == null)
              const Spacer()
            else
              ..._workspaces(context, commands, projects!),
            if (projects?.canAdd ?? false) ...[
              const Divider(height: 1, color: AleraTokens.borderSubtle),
              Container(
                height: AleraWebTokens.headerHeight,
                color: AleraTokens.surface,
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space8,
                  vertical: AleraTokens.space4,
                ),
                alignment: .centerLeft,
                child: OutlinedButton.icon(
                  onPressed: () => unawaited(projects!.add()),
                  icon: const Icon(
                    LucideIcons.folderPlus,
                    size: AleraTokens.space16,
                  ),
                  label: const Tr('Add Project'),
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }

  List<Widget> _workspaces(
    BuildContext context,
    WorkspaceCommands commands,
    ProjectCommands projects,
  ) {
    final runtimeId = widget.runtimeId;
    final catalog = commands.catalog;
    final snapshot = catalog.snapshot;
    final session = ref.watch(sidebarSessionProvider(runtimeId));
    final visits = ref.watch(workspaceNavigationProvider(runtimeId));
    final expanded = ref.watch(
      workbenchLayoutControllerProvider.select(
        (layout) => layout.expandedAgents,
      ),
    );
    final sections = commands.client.supportsWorkspaceSections;
    var prefs = ref.watch(sidebarPrefsProvider(runtimeId));
    if (prefs.groupBy == .section && !sections) {
      prefs = prefs.copyWith(groupBy: .project);
    }
    final listing = SidebarListing(
      projects: catalog.projects,
      workspaces: catalog.workspaces,
      sections: snapshot?.sections ?? const [],
      prefs: prefs,
      agents: catalog.agents,
      activity: ref.watch(agentActivityProvider(runtimeId)).value,
      lastUsed: snapshot?.activity ?? const {},
      terminalCounts: snapshot?.terminalTabCountByWorkspaceId ?? const {},
      selectedId: widget.selectedId,
      expandedBuckets: session.expandedBuckets,
      query: session.query,
    );
    final targets = listing.collapseTargets();
    VoidCallback? step(int by) {
      final next = visits.move(
        by,
        (id) => catalog.workspace(id)?.isArchived == false,
      );
      return next == null
          ? null
          : () => widget.onSelected(
              ref
                  .read(workspaceNavigationProvider(runtimeId).notifier)
                  .goTo(next),
            );
    }

    final canCreate =
        commands.canChange &&
        catalog.projects.any((project) => project.supportsLinkedWorkspaces);
    final activeProject = catalog.workspace(widget.selectedId)?.projectId;
    return [
      SidebarToolbar(
        prefs: prefs,
        count: listing.visibleCount,
        allCollapsed:
            !targets.isEmpty && listing.isCollapsed(targets, expanded),
        canCreate: canCreate,
        onBack: step(-1),
        onForward: step(1),
        onViewOptions: () => unawaited(
          showDialog<void>(
            context: context,
            builder: (_) => SidebarViewDialog(
              runtimeId: runtimeId,
              supportsSections: sections,
            ),
          ),
        ),
        onCollapseAll: targets.isEmpty
            ? null
            : () => _collapseAll(listing, expanded),
        onCreate: canCreate
            ? () => unawaited(
                commands.createIn(
                  catalog.projects
                      .where((project) => project.id == activeProject)
                      .firstOrNull,
                ),
              )
            : null,
      ),
      Padding(
        padding: const EdgeInsets.fromLTRB(
          AleraTokens.space12,
          AleraTokens.space4,
          AleraTokens.space12,
          AleraTokens.space8,
        ),
        child: DenseField(
          controller: _search,
          hintText: 'Search workspaces',
          onChanged: _find,
        ),
      ),
      const Divider(height: 1, color: AleraTokens.borderSubtle),
      Expanded(
        child: catalog.projects.isEmpty
            ? _NoProjects(
                onAdd: projects.canAdd ? () => unawaited(projects.add()) : null,
              )
            : SidebarList(
                runtimeId: runtimeId,
                rows: listing.rows(),
                query: session.query,
                prefs: prefs,
                commands: commands,
                selectedId: widget.selectedId,
                selectedTabId: widget.selectedTabId,
                onSelected: widget.onSelected,
              ),
      ),
    ];
  }
}

class const _NoProjects({required final VoidCallback? onAdd})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => AleraEmptyState(
    icon: LucideIcons.folder,
    title: context.tr('No projects yet'),
    message: context.tr(
      'Add a git repository to create workspaces with terminal tabs.',
    ),
    action: onAdd == null
        ? null
        : FilledButton(
            onPressed: onAdd,
            child: const Tr('Add Your First Project'),
          ),
  );
}
