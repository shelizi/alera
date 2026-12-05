import 'package:alera_mobile/src/features/workbench/presentation/section_picker_sheet.dart';

import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_status_dot.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/design_system/forms/alera_text_field.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/features/hosts/application/paired_hosts_controller.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/hosts/presentation/rename_host_dialog.dart';
import 'package:alera_mobile/src/features/projects/presentation/projects_screen.dart';
import 'package:alera_mobile/src/features/quotas/presentation/agent_quotas_screen.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/presentation/host_dashboard_screen.dart';
import 'package:alera_mobile/src/features/settings/presentation/host_settings_screen.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_view_prefs_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_rows.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_agent_expansion_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_search_controller.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/create_workspace_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_dashboard_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/archived_workspaces_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_existing_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_section_header.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_actions_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_agent_terminal_actions.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_row_widgets.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_view_options_sheet.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

enum _ScreenMenuAction {
  agents,
  existingTabs,
  archivedWorkspaces,
  projects,
  quotas,
  settings,
  hostDetails,
  renameHost,
}

/// Host detail screen: the workspace list mirroring the desktop sidebar,
/// with pinning, project grouping, and the parent/child tree.
class const RuntimeWorkspacesScreen({
  super.key,
  required final PairedHostProfile host,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final data = ref.watch(workspaceListControllerProvider(host.id));
    final prefs = ref.watch(mobileViewPrefsControllerProvider(host.id));
    final connection = ref.watch(hostConnectionControllerProvider(host.id));
    final currentHost =
        ref
            .watch(pairedHostsControllerProvider)
            .value
            ?.where((profile) => profile.id == host.id)
            .firstOrNull ??
        host;
    return Scaffold(
      appBar: AppBar(
        centerTitle: true,
        title: Stack(
          clipBehavior: .none,
          children: <Widget>[
            Text(currentHost.effectiveName, overflow: .ellipsis),
            Positioned(
              right: -AleraTokens.space12,
              top: -AleraTokens.space2,
              child: AleraStatusDot(
                // Riverpod keeps the previous value on an error state, so
                // hasValue alone would keep the dot green on a dead socket.
                active:
                    connection is AsyncData &&
                    connection.value?.isConnectionUsable == true,
                size: AleraTokens.spaceSm,
              ),
            ),
          ],
        ),
        actions: <Widget>[
          IconButton(
            tooltip: 'Host Settings',
            icon: const Icon(Icons.settings_outlined),
            onPressed: () => _handleMenu(
              context,
              ref,
              _ScreenMenuAction.settings,
              currentHost,
            ),
          ),
          PopupMenuButton<_ScreenMenuAction>(
            tooltip: 'Host management',
            onSelected: (action) =>
                _handleMenu(context, ref, action, currentHost),
            itemBuilder: (context) => const <PopupMenuEntry<_ScreenMenuAction>>[
              PopupMenuItem<_ScreenMenuAction>(
                value: .archivedWorkspaces,
                child: Text('Archived Workspaces'),
              ),
              PopupMenuItem<_ScreenMenuAction>(
                value: .hostDetails,
                child: Text('Host Details'),
              ),
              PopupMenuItem<_ScreenMenuAction>(
                value: .renameHost,
                child: Text('Rename Host'),
              ),
            ],
          ),
        ],
      ),
      body: SafeArea(
        child: switch ((data, prefs)) {
          (AsyncData(value: final listData), AsyncData())
              when listData.workspaces.isEmpty =>
            Column(
              children: <Widget>[
                _WorkspaceToolbar(hostId: host.id, data: listData),
                const Expanded(
                  child: AleraEmptyState(
                    title: 'No workspaces',
                    message: 'Create a workspace to get started.',
                    icon: AleraIcons.workspaces,
                  ),
                ),
              ],
            ),
          (
            AsyncData(value: final listData),
            AsyncData(value: final viewPrefs),
          ) =>
            _WorkspaceListBody(
              hostId: host.id,
              data: listData,
              prefs: viewPrefs,
            ),
          (AsyncError(:final error), _) => Column(
            children: <Widget>[
              _WorkspaceToolbar(hostId: host.id, data: data.value),
              Expanded(
                child: _ConnectionError(
                  error: error,
                  onRetry: () {
                    unawaited(_retryConnection(ref, host.id));
                  },
                ),
              ),
            ],
          ),
          _ => Column(
            children: <Widget>[
              _WorkspaceToolbar(hostId: host.id, data: data.value),
              const Expanded(child: Center(child: CircularProgressIndicator())),
            ],
          ),
        },
      ),
      bottomNavigationBar: SafeArea(
        top: false,
        child: _HostQuickActions(
          onSelected: (action) =>
              _handleMenu(context, ref, action, currentHost),
        ),
      ),
      floatingActionButton: data.value?.supportsMutations == true
          ? FloatingActionButton(
              tooltip: 'New Workspace',
              onPressed: () {
                Navigator.of(context).push(
                  MaterialPageRoute<bool>(
                    builder: (_) => CreateWorkspaceScreen(
                      hostId: host.id,
                      projects: data.value!.projects,
                      workspaces: data.value!.workspaces,
                      defaultAgentProfileId: data.value!.defaultAgentProfileId,
                      supportsPromptWorkspaceCreation:
                          data.value!.supportsPromptWorkspaceCreation,
                      supportsPromptImageUpload:
                          data.value!.supportsPromptImageUpload,
                      supportsPromptFileUpload:
                          data.value!.supportsPromptFileUpload,
                      supportsWorkspaceFiles:
                          data.value!.supportsWorkspaceFiles,
                    ),
                  ),
                );
              },
              child: const Icon(AleraIcons.add),
            )
          : null,
    );
  }

  Future<void> _retryConnection(WidgetRef ref, String hostId) async {
    try {
      await ref
          .read(hostConnectionControllerProvider(hostId).notifier)
          .requireUsableClient();
    } on Object {
      // The invalidated surface providers below render the connection error.
    } finally {
      ref.invalidate(workspaceListControllerProvider(hostId));
      ref.invalidate(mobileViewPrefsControllerProvider(hostId));
    }
  }

  Future<void> _handleMenu(
    BuildContext context,
    WidgetRef ref,
    _ScreenMenuAction action,
    PairedHostProfile currentHost,
  ) async {
    switch (action) {
      case _ScreenMenuAction.agents:
        if (context.mounted) {
          Navigator.of(context).push(
            MaterialPageRoute<void>(
              builder: (_) => MobileAgentDashboardScreen(hostId: host.id),
            ),
          );
        }
      case _ScreenMenuAction.existingTabs:
        if (context.mounted) {
          Navigator.of(context).push(
            MaterialPageRoute<void>(
              builder: (_) => MobileExistingTabsScreen(hostId: host.id),
            ),
          );
        }
      case _ScreenMenuAction.archivedWorkspaces:
        if (context.mounted) {
          Navigator.of(context).push(
            MaterialPageRoute<void>(
              builder: (_) => ArchivedWorkspacesScreen(hostId: host.id),
            ),
          );
        }
      case _ScreenMenuAction.hostDetails:
        if (context.mounted) {
          Navigator.of(context).push(
            MaterialPageRoute<void>(
              builder: (_) => HostDashboardScreen(host: currentHost),
            ),
          );
        }
      case _ScreenMenuAction.projects:
        if (context.mounted) {
          Navigator.of(context).push(
            MaterialPageRoute<void>(
              builder: (_) => ProjectsScreen(host: currentHost),
            ),
          );
        }
      case _ScreenMenuAction.quotas:
        if (context.mounted) {
          Navigator.of(context).push(
            MaterialPageRoute<void>(
              builder: (_) => AgentQuotasScreen(host: currentHost),
            ),
          );
        }
      case _ScreenMenuAction.settings:
        if (context.mounted) {
          Navigator.of(context).push(
            MaterialPageRoute<void>(
              builder: (_) => HostSettingsScreen(host: currentHost),
            ),
          );
        }
      case _ScreenMenuAction.renameHost:
        if (context.mounted) {
          await showRenameHostDialog(context, ref, currentHost);
        }
    }
  }
}

/// The four destinations are visible without opening the management menu.
class const _HostQuickActions({
  required final ValueChanged<_ScreenMenuAction> onSelected,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    const destinations = [
      (
        _ScreenMenuAction.agents,
        'Agents',
        'Agent Dashboard',
        Icons.smart_toy_outlined,
      ),
      (_ScreenMenuAction.existingTabs, 'Tabs', 'Find Existing Tab', Icons.tab),
      (
        _ScreenMenuAction.projects,
        'Projects',
        'Projects',
        Icons.folder_outlined,
      ),
      (_ScreenMenuAction.quotas, 'Quotas', 'Quotas', Icons.speed),
    ];
    return DecoratedBox(
      decoration: const BoxDecoration(
        border: Border(top: BorderSide(color: AleraTokens.border)),
      ),
      child: LayoutBuilder(
        builder: (context, constraints) {
          // Four labeled destinations on normal phones, horizontal scrolling
          // on unusually narrow windows or when text is enlarged.
          final scale = MediaQuery.textScalerOf(context).scale(12) / 12;
          final width = (constraints.maxWidth / destinations.length).clamp(
            AleraTokens.space48 + AleraTokens.space24 * scale,
            double.infinity,
          );
          return SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: Row(
              children: [
                for (final (action, label, tooltip, icon) in destinations)
                  SizedBox(
                    width: width,
                    child: Tooltip(
                      message: tooltip,
                      child: TextButton(
                        style: TextButton.styleFrom(
                          minimumSize: const Size(0, AleraTokens.minTapTarget),
                          padding: const EdgeInsets.symmetric(
                            vertical: AleraTokens.space6,
                            horizontal: AleraTokens.space4,
                          ),
                          shape: const RoundedRectangleBorder(),
                        ),
                        onPressed: () => onSelected(action),
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Icon(icon, size: AleraTokens.space20),
                            const SizedBox(height: AleraTokens.space2),
                            Text(
                              label,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: Theme.of(context).textTheme.labelSmall,
                            ),
                          ],
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          );
        },
      ),
    );
  }
}

class const _WorkspaceListBody({
  required final String hostId,
  required final WorkspaceListData data,
  required final MobileViewPrefs prefs,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final expandedWorkspaceIds =
        ref.watch(workspaceAgentExpansionControllerProvider(hostId)).value ??
        const <String>{};
    final rows = buildMobileWorkspaceRows(
      sections: data.sections,
      workspaces: data.workspaces,
      projects: data.projects,
      prefs: prefs,
      activity: data.activity,
      agentPresence: data.agentPresence,
      terminalTabCountByWorkspaceId: data.terminalTabCountByWorkspaceId,
      searchQuery: ref.watch(workspaceSearchControllerProvider(hostId)),
    );
    final prefsController = ref.read(
      mobileViewPrefsControllerProvider(hostId).notifier,
    );
    return RefreshIndicator(
      onRefresh: () async {
        ref.invalidate(workspaceListControllerProvider(hostId));
        await ref.read(workspaceListControllerProvider(hostId).future);
      },
      child: CustomScrollView(
        physics: const AlwaysScrollableScrollPhysics(),
        slivers: <Widget>[
          SliverAppBar(
            floating: true,
            snap: true,
            pinned: false,
            primary: false,
            automaticallyImplyLeading: false,
            backgroundColor: AleraTokens.bg,
            surfaceTintColor: Colors.transparent,
            elevation: 0,
            scrolledUnderElevation: 0,
            toolbarHeight: _WorkspaceToolbar.extent,
            titleSpacing: 0,
            centerTitle: false,
            title: SizedBox(
              width: .infinity,
              child: _WorkspaceToolbar(hostId: hostId, data: data),
            ),
          ),
          SliverPadding(
            padding: const EdgeInsets.only(bottom: AleraTokens.spaceXxl * 2),
            sliver: SliverList(
              delegate: SliverChildBuilderDelegate((context, index) {
                final row = rows[index];
                return switch (row) {
                  MobileCustomSectionHeaderRow() => MobileCustomSectionHeader(
                    hostId: hostId,
                    row: row,
                    supportsSections: data.supportsSections,
                  ),
                  MobilePinnedHeaderRow(:final count, :final collapsed) =>
                    MobileSectionHeader(
                      label: 'Pinned',
                      icon: AleraIcons.pin,
                      count: count,
                      collapsed: collapsed,
                      onToggle: prefsController.togglePinnedSection,
                    ),
                  MobileProjectHeaderRow(
                    :final projectId,
                    :final projectName,
                    :final count,
                    :final collapsed,
                  ) =>
                    MobileSectionHeader(
                      label: projectName,
                      icon: collapsed
                          ? AleraIcons.folder
                          : AleraIcons.folderOpen,
                      count: count,
                      collapsed: collapsed,
                      onToggle: () =>
                          prefsController.toggleProjectCollapsed(projectId),
                    ),
                  MobileAllHeaderRow(:final count, :final collapsed) =>
                    MobileSectionHeader(
                      label: 'All',
                      icon: AleraIcons.listView,
                      count: count,
                      collapsed: collapsed,
                      onToggle: prefsController.toggleAllSection,
                    ),
                  MobileWorkspaceEntryRow() => MobileWorkspaceListRow(
                    row: row,
                    terminalTabCount:
                        data.terminalTabCountByWorkspaceId[row
                            .entry
                            .workspace
                            .id] ??
                        0,
                    agentPresence: data.agentPresence
                        .where(
                          (status) =>
                              status.workspaceId == row.entry.workspace.id,
                        )
                        .toList(),
                    agentsExpanded: expandedWorkspaceIds.contains(
                      row.entry.workspace.id,
                    ),
                    onToggleAgents: () => ref
                        .read(
                          workspaceAgentExpansionControllerProvider(hostId)
                              .notifier,
                        )
                        .toggle(row.entry.workspace.id),
                    onAgentTap: (status) {
                      Navigator.of(context).push(
                        MaterialPageRoute<void>(
                          builder: (_) => WorkspaceTabsScreen(
                            hostId: hostId,
                            workspace: row.entry.workspace,
                            initialTabId: status.tabId,
                          ),
                        ),
                      );
                    },
                    onCloseAgent: (status) => closeWorkspaceAgentTerminal(
                      context,
                      ref,
                      status,
                      hostId: hostId,
                      workspaceId: row.entry.workspace.id,
                    ),
                    onTap: () {
                      Navigator.of(context).push(
                        MaterialPageRoute<void>(
                          builder: (_) => WorkspaceTabsScreen(
                            hostId: hostId,
                            workspace: row.entry.workspace,
                          ),
                        ),
                      );
                    },
                    onLongPress: () => showWorkspaceActionsSheet(
                      context,
                      ref,
                      hostId: hostId,
                      workspace: row.entry.workspace,
                      data: data,
                    ),
                    onMore: () => showWorkspaceActionsSheet(
                      context,
                      ref,
                      hostId: hostId,
                      workspace: row.entry.workspace,
                      data: data,
                    ),
                    onToggleChildren: () => prefsController
                        .toggleParentCollapsed(row.entry.workspace.id),
                  ),
                };
              }, childCount: rows.length),
            ),
          ),
        ],
      ),
    );
  }
}

class const _WorkspaceToolbar({
  required final String hostId,
  required final WorkspaceListData? data,
}) extends ConsumerWidget {
  static const double searchExtent =
      AleraTextField.denseHeight + AleraTokens.spaceSm * 2;
  static const double extent = searchExtent + AleraTokens.minTapTarget;

  Future<void> _changeView(
    BuildContext context,
    Future<void> Function() change,
  ) async {
    try {
      await change();
    } on Object catch (error) {
      if (context.mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text('Could not update view: $error')),
        );
      }
    }
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final controller = ref.read(
      workspaceSearchControllerProvider(hostId).notifier,
    );
    final prefs = ref.watch(mobileViewPrefsControllerProvider(hostId)).value;
    final prefsController = ref.read(
      mobileViewPrefsControllerProvider(hostId).notifier,
    );
    final canSwitchView = data != null && prefs != null;
    final groups = [
      (MobileWorkspaceGroupBy.none, 'List', 'Group workspaces as a list'),
      (
        MobileWorkspaceGroupBy.project,
        'Project',
        'Group workspaces by project',
      ),
      if (data?.supportsSections == true)
        (
          MobileWorkspaceGroupBy.section,
          'Section',
          'Group workspaces by section',
        ),
    ];
    final effectiveGroup =
        data?.supportsSections != true &&
            prefs?.groupBy == MobileWorkspaceGroupBy.section
        ? MobileWorkspaceGroupBy.project
        : prefs?.groupBy;
    return SizedBox(
      height: canSwitchView ? extent : searchExtent,
      child: Column(
        children: [
          SizedBox(
            height: searchExtent,
            child: Padding(
              padding: const EdgeInsets.fromLTRB(
                AleraTokens.spaceMd,
                AleraTokens.spaceSm,
                AleraTokens.spaceSm,
                AleraTokens.spaceSm,
              ),
              child: Row(
                children: <Widget>[
                  Expanded(
                    child: AleraSearchField(
                      dense: true,
                      hintText: 'Search workspaces',
                      onChanged: controller.setQuery,
                    ),
                  ),
                  const SizedBox(width: AleraTokens.spaceSm),
                  AleraIconButton(
                    tooltip: 'View Options',
                    onPressed: data == null
                        ? null
                        : () => showWorkspaceViewOptionsSheet(
                            context,
                            ref,
                            hostId: hostId,
                            data: data!,
                          ),
                    icon: AleraIcons.tune,
                    backgroundColor: AleraTokens.surfaceVariant,
                    borderColor: AleraTokens.border,
                  ),
                ],
              ),
            ),
          ),
          if (canSwitchView)
            SizedBox(
              height: AleraTokens.minTapTarget,
              child: SingleChildScrollView(
                key: const ValueKey('workspace-view-switches'),
                scrollDirection: Axis.horizontal,
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.spaceMd,
                ),
                child: Row(
                  children: [
                    for (final (group, label, tooltip) in groups)
                      Padding(
                        padding: const EdgeInsets.only(
                          right: AleraTokens.space4,
                        ),
                        child: Tooltip(
                          message: tooltip,
                          child: ChoiceChip(
                            label: Text(label),
                            selected: effectiveGroup == group,
                            showCheckmark: false,
                            labelStyle: Theme.of(context).textTheme.labelSmall,
                            onSelected: (selected) {
                              if (selected) {
                                unawaited(
                                  _changeView(
                                    context,
                                    () => prefsController.setGroupBy(group),
                                  ),
                                );
                              }
                            },
                          ),
                        ),
                      ),
                    const SizedBox(width: AleraTokens.spaceSm),
                    Tooltip(
                      message: 'Active Workspaces Only',
                      child: FilterChip(
                        label: const Text('Active'),
                        selected: prefs.showActiveWorkspacesOnly,
                        labelStyle: Theme.of(context).textTheme.labelSmall,
                        onSelected: (selected) => unawaited(
                          _changeView(
                            context,
                            () => prefsController.setShowActiveWorkspacesOnly(
                              selected,
                            ),
                          ),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class const _ConnectionError({
  required final Object error,
  required final VoidCallback onRetry,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final updateRequired = error is UnsupportedError;
    return AleraEmptyState(
      title: updateRequired ? 'Update required' : 'Connection failed',
      message: error.toString(),
      icon: updateRequired ? AleraIcons.systemUpdate : AleraIcons.cloudOff,
      action: FilledButton.icon(
        onPressed: onRetry,
        icon: const Icon(AleraIcons.sync),
        label: const Text('Retry'),
      ),
    );
  }
}
