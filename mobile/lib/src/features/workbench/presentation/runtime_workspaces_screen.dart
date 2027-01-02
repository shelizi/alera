import 'package:alera_mobile/src/features/workbench/presentation/mobile_offline_list_notice.dart';
import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location_coordinator.dart';
import 'package:alera_mobile/src/features/workbench/presentation/section_picker_sheet.dart';

import 'dart:async';
import 'dart:convert';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/features/management_agent/application/mobile_management_memories.dart';
import 'package:alera_mobile/src/features/management_agent/application/mobile_room_unread.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_bots_screen.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_gate.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_management_page.dart';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_status_dot.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/design_system/forms/alera_text_field.dart';
import 'package:alera_mobile/src/design_system/layout/directional_tab_transition.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/features/hosts/application/paired_hosts_controller.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/hosts/presentation/rename_host_dialog.dart';
import 'package:alera_mobile/src/features/projects/presentation/projects_screen.dart';
import 'package:alera_mobile/src/features/quotas/presentation/agent_quotas_screen.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/presentation/host_dashboard_screen.dart';
import 'package:alera_mobile/src/features/settings/presentation/host_settings_screen.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tab_swipe_region.dart';
import 'package:alera_mobile/src/features/workbench/presentation/host_section_activity.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_feed.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_view_prefs_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_list_visit_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_list_visit_view.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_rows.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_agent_expansion_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_search_controller.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_view_prefs.dart';
import 'package:alera_mobile/src/features/workbench/presentation/create_workspace_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_dashboard_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/archived_workspaces_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_section_header.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_actions_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_agent_terminal_actions.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_row_widgets.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_view_options_sheet.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

enum _ScreenMenuAction {
  projects,
  archivedWorkspaces,
  settings,
  hostDetails,
  renameHost,
}

extension _MobileHostSectionUi on MobileHostSection {
  String get label => switch (this) {
    MobileHostSection.chat => 'Chat',
    MobileHostSection.workspaces => 'Workspace',
    MobileHostSection.agents => 'Agents',
    MobileHostSection.quotas => 'Quotas',
  };

  String get tooltip => switch (this) {
    MobileHostSection.chat => 'Group Chat',
    MobileHostSection.workspaces => 'Workspaces',
    MobileHostSection.agents => 'Agents and Terminals',
    MobileHostSection.quotas => 'Quotas',
  };

  IconData get icon => switch (this) {
    MobileHostSection.chat => Icons.forum_outlined,
    MobileHostSection.workspaces => AleraIcons.workspaces,
    MobileHostSection.agents => Icons.smart_toy_outlined,
    MobileHostSection.quotas => Icons.speed,
  };
}

/// One route per paired host, with four independently retained sections.
/// A visited section stays mounted; unvisited sections do not request data.
class const RuntimeWorkspacesScreen({
  super.key,
  required final PairedHostProfile host,
  final MobileHostSection initialSection = MobileHostSection.chat,
  final bool recordInitialLocation = true,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<RuntimeWorkspacesScreen> createState() =>
      _RuntimeWorkspacesScreenState();
}

class _RuntimeWorkspacesScreenState
    extends ConsumerState<RuntimeWorkspacesScreen> {
  late MobileHostSection _selected;
  late final Set<MobileHostSection> _visited;
  late final LastOpenedLocationCoordinator _locationCoordinator;
  ModalRoute<dynamic>? _route;

  /// Nobody chose the chat yet, so a Host without one shows its workspaces.
  late bool _chatByDefault = widget.initialSection == MobileHostSection.chat;

  /// Another number leads the chat back to the group.
  int _chat = 0;

  @override
  void initState() {
    super.initState();
    _selected = widget.initialSection;
    _visited = <MobileHostSection>{widget.initialSection};
    _locationCoordinator = ref.read(lastOpenedLocationCoordinatorProvider);
    aleraRouteObserver.addRoutePopListener(_handleRoutePop);
    if (widget.recordInitialLocation) {
      _recordCurrentHost();
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _route = ModalRoute.of(context);
  }

  @override
  void dispose() {
    aleraRouteObserver.removeRoutePopListener(_handleRoutePop);
    super.dispose();
  }

  void _handleRoutePop(Route<dynamic> route, Route<dynamic>? previousRoute) {
    if (mounted && route is PageRoute && identical(previousRoute, _route)) {
      _recordCurrentHost();
    }
  }

  void _recordCurrentHost() {
    _locationCoordinator.recordHost(
      hostId: widget.host.id,
      runtimeId: widget.host.runtimeId,
      section: _selected,
    );
  }

  @override
  void didUpdateWidget(RuntimeWorkspacesScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.host.id != widget.host.id) {
      _selected = MobileHostSection.chat;
      _chatByDefault = true;
      _visited
        ..clear()
        ..add(_selected);
      _recordCurrentHost();
    }
  }

  void _select(MobileHostSection section) {
    if (!mounted ||
        section == _selected ||
        ModalRoute.of(context)?.isCurrent == false) {
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _chatByDefault = false;
      _selected = section;
      _visited.add(section);
    });
    _recordCurrentHost();
  }

  void _chatAvailable(bool available) {
    if (!_chatByDefault) return;
    setState(() {
      _chatByDefault = false;
      if (available) return;
      _selected = MobileHostSection.workspaces;
      _visited.add(_selected);
    });
    if (!available) _recordCurrentHost();
  }

  /// Always leads to the group chat, also from a conversation or their list.
  void _selectChat(PairedHostProfile host) {
    if (ModalRoute.of(context)?.isCurrent == false) return;
    ref
            .read(mobileManagementMemoriesProvider)
            .of(host.id, mobileManagementIdentity(host))
            .agent
            .selectedRoom ??=
        '';
    setState(() => _chat++);
    _select(MobileHostSection.chat);
  }

  void _swipe(int direction) {
    final next = _selected.index + direction;
    if (next >= 0 && next < MobileHostSection.values.length) {
      _select(MobileHostSection.values[next]);
    }
  }

  Widget _page(MobileHostSection section, PairedHostProfile host) =>
      switch (section) {
        MobileHostSection.chat => MobileManagementPage(
          host: host,
          groupRequest: _chat,
          onAvailable: _chatAvailable,
        ),
        MobileHostSection.workspaces => _WorkspaceOverview(
          host: host,
          onShowChat: () => _selectChat(host),
        ),
        MobileHostSection.agents => MobileAgentDashboardScreen(hostId: host.id),
        MobileHostSection.quotas => AgentQuotasScreen(host: host),
      };

  @override
  Widget build(BuildContext context) {
    final host =
        ref
            .watch(pairedHostsControllerProvider)
            .value
            ?.where((profile) => profile.id == widget.host.id)
            .firstOrNull ??
        widget.host;
    final agents = ref.watch(mobileAgentAttentionCountProvider(host.id));
    final unread = ref.watch(mobileRoomUnreadProvider(host.id));

    return Scaffold(
      body: WorkspaceTabSwipeRegion(
        // In the chat, a finger that moves sideways answers a message.
        canStart: () =>
            _selected != MobileHostSection.chat &&
            MediaQuery.viewInsetsOf(context).bottom == 0,
        onSwitch: _swipe,
        child: DirectionalTabTransition(
          key: ValueKey(host.id),
          pageIdentity: _selected,
          index: _selected.index,
          child: _HostSectionPages(
            selected: _selected,
            visited: _visited,
            builder: (section) => _page(section, host),
          ),
        ),
      ),
      bottomNavigationBar: SafeArea(
        top: false,
        child: _HostSectionBar(
          selected: _selected,
          counts: {
            MobileHostSection.chat: unread,
            MobileHostSection.agents: agents,
          },
          onSelected: (section) => section == MobileHostSection.chat
              ? _selectChat(host)
              : _select(section),
        ),
      ),
    );
  }
}

/// Each section owns its primary scroll controller. A single host route
/// must not share one PrimaryScrollController among four mounted lists.
class const _HostSectionPages({
  required final MobileHostSection selected,
  required final Set<MobileHostSection> visited,
  required final Widget Function(MobileHostSection) builder,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => IndexedStack(
    index: selected.index,
    sizing: StackFit.expand,
    children: [
      for (final section in MobileHostSection.values)
        if (visited.contains(section))
          _RetainedHostSection(
            key: ValueKey(section),
            active: section == selected,
            child: builder(section),
          )
        else
          SizedBox.shrink(key: ValueKey(section)),
    ],
  );
}

class const _RetainedHostSection({
  super.key,
  required final bool active,
  required final Widget child,
}) extends StatefulWidget {
  @override
  State<_RetainedHostSection> createState() => _RetainedHostSectionState();
}

class _RetainedHostSectionState extends State<_RetainedHostSection> {
  final _scroll = ScrollController();

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => HostSectionActivity(
    active: widget.active,
    child: TickerMode(
      enabled: widget.active,
      child: HeroMode(
        enabled: widget.active,
        child: ExcludeFocus(
          excluding: !widget.active,
          child: ExcludeSemantics(
            excluding: !widget.active,
            child: PrimaryScrollController(
              controller: _scroll,
              child: widget.child,
            ),
          ),
        ),
      ),
    ),
  );
}

/// The original workspace list, now one of the four Host sections.
class const _WorkspaceOverview({
  required final PairedHostProfile host,
  required final VoidCallback onShowChat,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<_WorkspaceOverview> createState() => _WorkspaceOverviewState();
}

class _WorkspaceOverviewState extends ConsumerState<_WorkspaceOverview> {
  PairedHostProfile get host => widget.host;

  void _openBots() {
    final memories = ref
        .read(mobileManagementMemoriesProvider)
        .of(host.id, mobileManagementIdentity(host));
    final navigator = Navigator.of(context);
    unawaited(
      navigator.push<void>(
        MaterialPageRoute(
          builder: (_) => MobileBotsScreen(
            host: host,
            memory: memories.bots,
            onRoomMessage: (id) {
              memories.agent.wantMessage(id);
              navigator.pop();
              if (mounted) widget.onShowChat();
            },
          ),
        ),
      ),
    );
  }

  late final _query = TextEditingController(
    text: ref.read(workspaceSearchControllerProvider(host.id)),
  );

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    // Keep the draft even when the floating search toolbar is recycled by
    // the sliver or a sidebar refresh temporarily shows an empty state.
    ref.listen(workspaceSearchControllerProvider(host.id), (_, value) {
      if (_query.text != value) {
        _query.value = TextEditingValue(
          text: value,
          selection: TextSelection.collapsed(offset: value.length),
        );
      }
    });
    final data = ref.watch(workspaceListControllerProvider(host.id));
    final prefs = ref.watch(mobileViewPrefsControllerProvider(host.id));
    final connection = ref.watch(hostConnectionControllerProvider(host.id));
    final currentHost = host;
    final clientState = ref.watch(workspaceClientProvider(host.id));
    final source = clientState is AsyncData && !clientState.isLoading
        ? clientState.value
        : null;
    final listData = data.value;
    final viewPrefs = prefs.value;
    final sameSource =
        listData != null &&
        (listData.source == null
            ? data is AsyncData && !data.isLoading
            : identical(source, listData.source));
    // What was loaded stays readable while the Host is unreachable. It is
    // verified again, and can be acted on, once the current connection has
    // answered.
    final showList = listData != null && viewPrefs != null;
    final unreachable = data.hasError || prefs.hasError || clientState.hasError;
    final verified =
        showList &&
        sameSource &&
        !unreachable &&
        data is AsyncData &&
        !data.isLoading &&
        prefs is AsyncData &&
        !prefs.isLoading;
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
          if (connection.value?.runtimeCapabilities.contains(
                mobileBotsCapability,
              ) ??
              false)
            IconButton(
              key: const Key('open-mobile-bots'),
              tooltip: managementText(context, 'Bots'),
              icon: const Icon(Icons.forum_outlined),
              onPressed: _openBots,
            ),
          IconButton(
            tooltip: mobileText(context, 'Host Settings'),
            icon: const Icon(Icons.settings_outlined),
            onPressed: () => _handleMenu(
              context,
              ref,
              _ScreenMenuAction.settings,
              currentHost,
            ),
          ),
          PopupMenuButton<_ScreenMenuAction>(
            tooltip: mobileText(context, 'Host management'),
            onSelected: (action) =>
                _handleMenu(context, ref, action, currentHost),
            itemBuilder: (context) => const <PopupMenuEntry<_ScreenMenuAction>>[
              PopupMenuItem<_ScreenMenuAction>(
                value: .projects,
                child: ListTile(
                  dense: true,
                  contentPadding: EdgeInsets.zero,
                  leading: Icon(Icons.folder_outlined),
                  title: MobileText('Manage Projects'),
                ),
              ),
              PopupMenuDivider(),
              PopupMenuItem<_ScreenMenuAction>(
                value: .archivedWorkspaces,
                child: MobileText('Archived Workspaces'),
              ),
              PopupMenuItem<_ScreenMenuAction>(
                value: .hostDetails,
                child: MobileText('Host Details'),
              ),
              PopupMenuItem<_ScreenMenuAction>(
                value: .renameHost,
                child: MobileText('Rename Host'),
              ),
            ],
          ),
        ],
      ),
      body: SafeArea(
        child: showList
            ? _WorkspaceListBody(
                key: ValueKey(host.id),
                hostId: host.id,
                data: listData,
                prefs: viewPrefs,
                query: _query,
                verified: verified,
                unreachable: unreachable,
              )
            : Column(
                children: [
                  _WorkspaceToolbar(hostId: host.id, data: null, query: _query),
                  Expanded(
                    child: data.hasError || prefs.hasError
                        ? _ConnectionError(
                            error: data.error ?? prefs.error!,
                            onRetry: () =>
                                unawaited(_retryConnection(ref, host.id)),
                          )
                        : MobileCachedListPreview(
                            scope: (host.id, MobileListKind.workspaces),
                            source: source,
                            fallback: const Center(
                              child: CircularProgressIndicator(),
                            ),
                          ),
                  ),
                ],
              ),
      ),
      floatingActionButton: verified && listData.supportsMutations
          ? FloatingActionButton(
              tooltip: mobileText(context, 'New Workspace'),
              onPressed: () {
                Navigator.of(context).push(
                  MaterialPageRoute<bool>(
                    builder: (_) => CreateWorkspaceScreen(
                      hostId: host.id,
                      projects: listData.projects,
                      workspaces: listData.workspaces,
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
      case _ScreenMenuAction.projects:
        if (HostSectionActivity.canNavigate(context)) {
          await Navigator.of(context).push<void>(
            MaterialPageRoute<void>(
              builder: (_) => ProjectsScreen(host: currentHost),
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

/// Four compact destinations, with an accessible selected state. Normal
/// phone widths show all four; large text or narrow windows scroll instead.
class const _HostSectionBar({
  required final MobileHostSection selected,

  /// What waits in a section, such as Agents with a question or an unread
  /// result.
  required final Map<MobileHostSection, int> counts,
  required final ValueChanged<MobileHostSection> onSelected,
}) extends StatefulWidget {
  @override
  State<_HostSectionBar> createState() => _HostSectionBarState();
}

class _HostSectionBarState extends State<_HostSectionBar> {
  final _scroll = ScrollController();
  final _keys = {
    for (final section in MobileHostSection.values) section: GlobalKey(),
  };
  int _revision = 0;

  @override
  void didUpdateWidget(_HostSectionBar oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.selected == widget.selected) return;
    final revision = ++_revision;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || revision != _revision || !_scroll.hasClients) return;
      final context = _keys[widget.selected]?.currentContext;
      if (context == null || _scroll.position.maxScrollExtent == 0) return;
      unawaited(
        Scrollable.ensureVisible(
          context,
          alignment: .5,
          duration: const Duration(milliseconds: 160),
          curve: Curves.easeOutCubic,
        ),
      );
    });
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: colors.surface,
        border: const Border(top: BorderSide(color: AleraTokens.border)),
      ),
      child: LayoutBuilder(
        builder: (context, constraints) {
          final scale = MediaQuery.textScalerOf(context).scale(12) / 12;
          final width = (constraints.maxWidth / MobileHostSection.values.length)
              .clamp(56.0 * scale.clamp(1.0, double.infinity), double.infinity);
          return SingleChildScrollView(
            controller: _scroll,
            scrollDirection: Axis.horizontal,
            child: Row(
              children: [
                for (final section in MobileHostSection.values)
                  // As wide as its word needs: the bar scrolls rather than
                  // cut one short.
                  ConstrainedBox(
                    key: _keys[section],
                    constraints: BoxConstraints(minWidth: width),
                    child: Semantics(
                      selected: widget.selected == section,
                      child: Tooltip(
                        message: mobileText(context, section.tooltip),
                        child: TextButton(
                          key: ValueKey('host-section-${section.name}'),
                          style: TextButton.styleFrom(
                            foregroundColor: widget.selected == section
                                ? colors.primary
                                : colors.onSurfaceVariant,
                            backgroundColor: widget.selected == section
                                ? colors.primaryContainer.withValues(alpha: .30)
                                : Colors.transparent,
                            minimumSize: const Size(
                              0,
                              AleraTokens.minTapTarget,
                            ),
                            padding: const EdgeInsets.symmetric(
                              vertical: AleraTokens.space6,
                              horizontal: AleraTokens.space2,
                            ),
                            shape: const RoundedRectangleBorder(),
                          ),
                          onPressed: () => widget.onSelected(section),
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Badge.count(
                                count: widget.counts[section] ?? 0,
                                isLabelVisible:
                                    (widget.counts[section] ?? 0) > 0,
                                child: Icon(
                                  section.icon,
                                  size: AleraTokens.space20,
                                ),
                              ),
                              const SizedBox(height: AleraTokens.space2),
                              Text(
                                mobileText(context, section.label),
                                maxLines: 1,
                                softWrap: false,
                                style: Theme.of(context).textTheme.labelSmall
                                    ?.copyWith(
                                      color: widget.selected == section
                                          ? colors.primary
                                          : colors.onSurfaceVariant,
                                      fontWeight: widget.selected == section
                                          ? FontWeight.w600
                                          : FontWeight.normal,
                                    ),
                              ),
                            ],
                          ),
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
  super.key,
  required final String hostId,
  required final WorkspaceListData data,
  required final MobileViewPrefs prefs,
  required final TextEditingController query,
  required final bool verified,
  required final bool unreachable,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final expandedWorkspaceIds =
        ref.watch(workspaceAgentExpansionControllerProvider(hostId)).value ??
        const <String>{};
    final search = ref.watch(workspaceSearchControllerProvider(hostId));
    final rows = buildMobileWorkspaceRows(
      sections: data.sections,
      workspaces: data.workspaces,
      projects: data.projects,
      prefs: prefs,
      activity: data.activity,
      agentPresence: data.agentPresence,
      terminalTabCountByWorkspaceId: data.terminalTabCountByWorkspaceId,
      searchQuery: search,
    );
    final prefsController = ref.read(
      mobileViewPrefsControllerProvider(hostId).notifier,
    );
    final presenceByWorkspace = <String, List<AgentPresenceSummary>>{};
    for (final status in data.agentPresence) {
      presenceByWorkspace.putIfAbsent(status.workspaceId, () => []).add(status);
    }
    final keys = {
      for (var i = 0; i < rows.length; i++) _workspaceRowKey(rows[i]): i,
    };
    // Only the hash is retained, not the search text or filter identifiers.
    final viewKey = Object.hash(search, jsonEncode(prefs.toJson())).toString();
    return MobileListViewport(
      scope: (hostId, MobileListKind.workspaces),
      source: data.source,
      viewKey: viewKey,
      verified: verified,
      labels: rows.length > MobileListVisitCache.maxLabels
          ? null
          : [for (final row in rows) _workspaceRowLabel(context, row)],
      builder: (scroll) => Stack(
        children: [
          RefreshIndicator(
            onRefresh: () async {
              ref.invalidate(workspaceListControllerProvider(hostId));
              try {
                await ref.read(workspaceListControllerProvider(hostId).future);
              } on Object {
                // The line about the connection says it.
              }
            },
            child: CustomScrollView(
              controller: scroll,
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
                    child: IgnorePointer(
                      ignoring: !verified,
                      child: _WorkspaceToolbar(
                        hostId: hostId,
                        data: data,
                        query: query,
                      ),
                    ),
                  ),
                ),
                if (data.workspaces.isEmpty)
                  SliverFillRemaining(
                    hasScrollBody: false,
                    child: AleraEmptyState(
                      title: mobileText(context, 'No workspaces'),
                      message: mobileText(
                        context,
                        'Create a workspace to get started.',
                      ),
                      icon: AleraIcons.workspaces,
                    ),
                  )
                else
                  SliverPadding(
                    padding: const EdgeInsets.only(
                      bottom: AleraTokens.spaceXxl * 2,
                    ),
                    sliver: SliverList(
                      delegate: SliverChildBuilderDelegate(
                        (context, index) {
                          final row = rows[index];
                          return IgnorePointer(
                            key: ValueKey(_workspaceRowKey(row)),
                            ignoring: !verified,
                            child: switch (row) {
                              MobileCustomSectionHeaderRow() =>
                                MobileCustomSectionHeader(
                                  hostId: hostId,
                                  row: row,
                                  supportsSections: data.supportsSections,
                                ),
                              MobilePinnedHeaderRow(
                                :final count,
                                :final collapsed,
                              ) =>
                                MobileSectionHeader(
                                  label: mobileText(context, 'Pinned'),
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
                                  onToggle: () => prefsController
                                      .toggleProjectCollapsed(projectId),
                                ),
                              MobileAllHeaderRow(
                                :final count,
                                :final collapsed,
                              ) =>
                                MobileSectionHeader(
                                  label: mobileText(context, 'All'),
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
                                agentPresence:
                                    presenceByWorkspace[row
                                        .entry
                                        .workspace
                                        .id] ??
                                    const [],
                                agentsExpanded: expandedWorkspaceIds.contains(
                                  row.entry.workspace.id,
                                ),
                                onToggleAgents: () => ref
                                    .read(
                                      workspaceAgentExpansionControllerProvider(
                                        hostId,
                                      ).notifier,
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
                                onCloseAgent: (status) =>
                                    closeWorkspaceAgentTerminal(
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
                                onToggleChildren: () =>
                                    prefsController.toggleParentCollapsed(
                                      row.entry.workspace.id,
                                    ),
                              ),
                            },
                          );
                        },
                        childCount: rows.length,
                        findChildIndexCallback: (key) =>
                            key is ValueKey ? keys[key.value] : null,
                      ),
                    ),
                  ),
              ],
            ),
          ),
          if (unreachable)
            const Positioned(
              left: 0,
              right: 0,
              bottom: 0,
              child: MobileOfflineListNotice(),
            )
          else if (!verified)
            const Positioned(
              top: 0,
              left: 0,
              right: 0,
              child: LinearProgressIndicator(minHeight: 2),
            ),
        ],
      ),
    );
  }
}

Object _workspaceRowKey(MobileWorkspaceRow row) => switch (row) {
  MobilePinnedHeaderRow() => 'pinned',
  MobileAllHeaderRow() => 'all',
  MobileProjectHeaderRow(:final projectId) => ('project', projectId),
  MobileCustomSectionHeaderRow(:final section) => ('section', section?.id),
  MobileWorkspaceEntryRow(:final entry, :final isPinnedCopy) => (
    'workspace',
    entry.workspace.id,
    isPinnedCopy,
  ),
};

MobileListLabel _workspaceRowLabel(
  BuildContext context,
  MobileWorkspaceRow row,
) => switch (row) {
  MobilePinnedHeaderRow() => MobileListLabel(
    title: mobileText(context, 'Pinned'),
    header: true,
  ),
  MobileAllHeaderRow() => MobileListLabel(
    title: mobileText(context, 'All'),
    header: true,
  ),
  MobileProjectHeaderRow(:final projectName) => MobileListLabel(
    title: projectName,
    header: true,
  ),
  MobileCustomSectionHeaderRow(:final section) => MobileListLabel(
    title: section?.name ?? mobileText(context, 'Others'),
    header: true,
  ),
  MobileWorkspaceEntryRow(:final entry) => MobileListLabel(
    title: entry.workspace.name,
    depth: entry.depth,
  ),
};

class const _WorkspaceToolbar({
  required final String hostId,
  required final WorkspaceListData? data,
  required final TextEditingController query,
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
          SnackBar(
            content: MobileText(
              'Could not update view: {error}',
              values: {'error': error},
            ),
          ),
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
                      hintText: mobileText(context, 'Search workspaces'),
                      controller: query,
                      onChanged: controller.setQuery,
                    ),
                  ),
                  const SizedBox(width: AleraTokens.spaceSm),
                  AleraIconButton(
                    tooltip: mobileText(context, 'View Options'),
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
                          message: mobileText(context, tooltip),
                          child: ChoiceChip(
                            label: MobileText(label),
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
                      message: mobileText(context, 'Active Workspaces Only'),
                      child: FilterChip(
                        label: const MobileText('Active'),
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
      title: mobileText(
        context,
        updateRequired ? 'Update required' : 'Connection failed',
      ),
      message: mobileText(context, error.toString()),
      icon: updateRequired ? AleraIcons.systemUpdate : AleraIcons.cloudOff,
      action: FilledButton.icon(
        onPressed: onRetry,
        icon: const Icon(AleraIcons.sync),
        label: const MobileText('Retry'),
      ),
    );
  }
}
