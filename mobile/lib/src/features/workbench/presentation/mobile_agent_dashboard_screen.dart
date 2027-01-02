import 'dart:async';

import 'package:alera_mobile/src/features/workbench/presentation/mobile_offline_list_notice.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/core/agent_descriptors.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_activity.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_sidebar_snapshot.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_activity_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_feed.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_type_filter_provider.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_search_index.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_list_visit_cache.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_list_visit_view.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_dashboard_actions.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_dashboard_launch_dialog.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_dashboard_batch_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_feed_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_type_filter_menu.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_existing_tab_actions.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_other_terminals.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_context_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_history_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_agent_run_groups.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_identity_icon.dart'
    hide canonicalAgentId;
import 'package:alera_mobile/src/features/workbench/presentation/agent_run_state_indicator.dart';
import 'package:alera_mobile/src/features/workbench/presentation/host_section_activity.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// Every Agent and every other terminal of one paired Host, across projects.
class const MobileAgentDashboardScreen({
  super.key,
  required final String hostId,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<MobileAgentDashboardScreen> createState() =>
      _MobileAgentDashboardScreenState();
}

class _MobileAgentDashboardScreenState
    extends ConsumerState<MobileAgentDashboardScreen>
    with MobileExistingTabActions {
  @override
  String get tabsHostId => widget.hostId;

  /// The other terminals stay as they are when a search or another view
  /// builds a new list around them.
  final _otherTerminals = GlobalKey();

  static final _logger = Logger('MobileAgentDashboardScreen');
  final _query = TextEditingController();
  bool _opening = false;
  bool _mutating = false;
  bool _composingSteer = false;
  bool _managing = false;
  DashboardAgentLaunchRequest? _pendingLaunch;
  late var _view = _newView();

  /// The activity list is the first page with a Host that supports it.
  bool _dashboard = false;
  final _collapsed = <WorkspaceAgentGroupKind>{};
  bool _needsYou = false;
  bool _showHidden = false;
  bool _board = false;
  WorkspaceAgentGroupKind _column = WorkspaceAgentGroupKind.waiting;
  AgentTypeFilterController? _listenedTypeFilter;

  void _onTypeFilterChanged() {
    if (mounted) setState(() {});
  }

  void _bindTypeFilter(AgentTypeFilterController filter) {
    if (identical(_listenedTypeFilter, filter)) return;
    _listenedTypeFilter?.removeListener(_onTypeFilterChanged);
    _listenedTypeFilter = filter..addListener(_onTypeFilterChanged);
    unawaited(filter.load());
  }

  @override
  void didUpdateWidget(covariant MobileAgentDashboardScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.hostId != widget.hostId) {
      _view = _newView();
      forgetTabActions();
      _dashboard = false;
      _managing = false;
      _collapsed.clear();
      _needsYou = false;
      _showHidden = false;
      _board = false;
      _column = WorkspaceAgentGroupKind.waiting;
    }
  }

  WorkspaceListData? _indexedSnapshot;
  MobileAgentDashboardIndex? _dashboardIndex;
  List<MobileAgentDashboardGroup> _groups(
    WorkspaceListData data, [
    String query = '',
  ]) {
    if (!identical(_indexedSnapshot, data)) {
      _indexedSnapshot = data;
      _dashboardIndex = MobileAgentDashboardIndex(
        workspaces: data.workspaces,
        projects: data.projects,
        presence: data.agentPresence,
        pinnedTerminalTabs: data.pinnedTerminalTabs,
      );
    }
    return _dashboardIndex!.search(query);
  }

  MobileAgentDashboardEntry? _current(MobileAgentDashboardEntry observed) {
    final data = ref
        .read(workspaceListControllerProvider(widget.hostId))
        .asData
        ?.value;
    if (data == null) return null;
    return _groups(data)
        .expand((group) => group.entries)
        .where((entry) => entry.identity == observed.identity)
        .firstOrNull;
  }

  /// Tells the Host once for all completions marked in one step.
  MobileAgentDashboardViewState _newView() {
    final provider = mobileAgentActivityControllerProvider(widget.hostId);
    final marked = <bool, List<MobileAgentTurn>>{};
    void tellHost() {
      final changes = Map.of(marked);
      marked.clear();
      if (!mounted || ref.read(provider).value == null) return;
      final controller = ref.read(provider.notifier);
      for (final MapEntry(key: read, value: turns) in changes.entries) {
        unawaited(
          controller.mark(read ? MobileAgentActivityMark.read : .unread, turns),
        );
      }
    }

    return MobileAgentDashboardViewState()
      ..onRead = (entry, read) {
        if (marked.isEmpty) scheduleMicrotask(tellHost);
        marked.putIfAbsent(read, () => []).add((
          tabId: entry.presence.tabId,
          finishedAt: entry.presence.stateStartedMicroseconds,
        ));
      };
  }

  void _toggleHidden(MobileAgentDashboardEntry observed) {
    final current = _current(observed);
    if (current != null) setState(() => _view.toggleHidden(current));
  }

  void _setRead(MobileAgentDashboardEntry observed, bool read) {
    if (!mounted) return;
    final current = _current(observed);
    if (current != null && _view.setRead(observed, current, read)) {
      setState(() {});
    }
  }

  Future<void> _manageAgents() async {
    if (_managing || _mutating || _opening || _composingSteer || !mounted) {
      return;
    }
    final host = widget.hostId;
    final view = _view;
    _managing = true;
    FocusManager.instance.primaryFocus?.unfocus();
    try {
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => MobileAgentDashboardBatchScreen(
            hostId: host,
            view: view,
            scopeCurrent: () =>
                mounted && widget.hostId == host && identical(_view, view),
          ),
        ),
      );
    } finally {
      if (mounted && widget.hostId == host && identical(_view, view)) {
        setState(() => _managing = false);
      }
    }
  }

  Widget _dashboardContent(
    WorkspaceListData data,
    String query,
    bool canInterrupt,
    bool canSteer,
    bool canPin,
    Future<void> Function() refresh,
    bool verified,
    Map<String, MobileAgentActivity>? activity,
  ) {
    final typeFilter = ref.watch(mobileAgentTypeFilterProvider);
    _bindTypeFilter(typeFilter);
    final allGroups = _groups(data);
    final all = allGroups.expand((group) => group.entries).toList();
    _view.reconcile(all);
    if (activity != null) {
      _view.followHost(all, activity);
      if (!_dashboard) {
        return MobileAgentFeedView(
          key: ValueKey(widget.hostId),
          hostId: widget.hostId,
          query: query,
          typeFilter: typeFilter,
          onOpen: _openFeedRow,
          onShowDashboard: () => setState(() => _dashboard = true),
          actions: this,
          otherTerminalsKey: _otherTerminals,
          onRefresh: () async {
            await refresh();
            if (!mounted) return;
            await ref
                .read(
                  mobileAgentActivityControllerProvider(widget.hostId).notifier,
                )
                .refresh();
          },
        );
      }
    }
    final scopedGroups = _view.visibleGroups(
      _groups(data, query),
      query: '',
      needsReviewOnly: _needsYou,
      showHidden: _showHidden,
    );
    final typeOptions = buildAgentTypeFilterOptions(
      rawTypes: [
        for (final group in scopedGroups)
          for (final entry in group.entries) entry.presence.agentType,
      ],
      selected: typeFilter.selected,
      canonical: canonicalAgentId,
      labelForKey: (key) => resolveAgentFilterLabel(
        context,
        key,
        displayName: (id) => canonicalAgentDisplayNames[id] ?? id,
      ),
    );
    final selectedTypeLabels = [
      for (final option in typeOptions)
        if (option.selected) option.label,
    ];
    final groups = [
      for (final kind in WorkspaceAgentGroupKind.values)
        MobileAgentDashboardGroup(
          kind: kind,
          entries: [
            for (final entry
                in (scopedGroups
                        .where((group) => group.kind == kind)
                        .firstOrNull
                        ?.entries ??
                    const <MobileAgentDashboardEntry>[]))
              if (typeFilter.matches(
                entry.presence.agentType,
                canonical: canonicalAgentId,
              ))
                entry,
          ],
        ),
    ];
    final needsReviewCount = all
        .where(
          (entry) =>
              entry.needsReview &&
              typeFilter.matches(
                entry.presence.agentType,
                canonical: canonicalAgentId,
              ),
        )
        .length;
    final total = groups.fold(0, (sum, group) => sum + group.entries.length);
    Widget tile(MobileAgentDashboardEntry entry) => _AgentDashboardTile(
      key: ValueKey(_dashboardRowKey(entry)),
      entry: entry,
      hidden: _view.isHidden(entry),
      unread: _view.isUnread(entry),
      expanded: _view.isExpanded(entry),
      onToggleHidden: () => _toggleHidden(entry),
      onRead: entry.completionRevision == null
          ? null
          : () => _setRead(entry, _view.isUnread(entry)),
      onExpand: () => setState(() => _view.toggleExpanded(entry)),
      onTap: () => _openAgent(entry),
      onContext: () => _showContext(entry),
      showSteer: canSteer,
      onSteer:
          canSteer &&
              verified &&
              entry.presence.canSteer &&
              !_mutating &&
              !_opening
          ? () => _steerAgent(entry)
          : null,
      showPin: canPin && data.pinnedTerminalTabs != null,
      onPin:
          canPin &&
              verified &&
              data.pinnedTerminalTabs != null &&
              !_mutating &&
              !_opening
          ? () => _pinAgent(entry)
          : null,
      onInterrupt:
          canInterrupt && verified && entry.presence.canInterrupt && !_mutating
          ? () => _interruptAgent(entry)
          : null,
      onClose: data.supportsMutations && verified && !_mutating
          ? () => _closeAgent(entry)
          : null,
    );
    Widget empty({bool column = false}) => typeFilter.isActive && !column
        ? FilteredAgentTypesEmptyState(
            selectedLabels: selectedTypeLabels,
            onClear: typeFilter.clear,
            keyPrefix: 'mobile-dashboard-type-filter',
            message:
                '${mobileText(context, 'No Agents match the selected types')}: ${selectedTypeLabels.join(', ')}',
            clearLabel: mobileText(context, 'Clear Filter'),
          )
        : AleraEmptyState(
            title: mobileText(
              context,
              typeFilter.isActive && column
                  ? 'No matching items'
                  : all.isEmpty
                  ? 'No running agents'
                  : column
                  ? 'No agents in this status'
                  : _needsYou
                  ? 'No matching agents need you'
                  : 'No matching agents',
            ),
            message: mobileText(
              context,
              all.isEmpty
                  ? 'Open an agent terminal on the host.'
                  : column
                  ? 'Select another status.'
                  : 'Change the filter or search.',
            ),
          );
    Widget header(MobileAgentDashboardGroup group, {bool collapse = false}) {
      final isCollapsed = _collapsed.contains(group.kind);
      final toggle = collapse
          ? () => setState(() {
              if (!_collapsed.add(group.kind)) _collapsed.remove(group.kind);
            })
          : null;
      return InkWell(
        onTap: toggle,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(
            AleraTokens.space12,
            AleraTokens.space8,
            AleraTokens.space4,
            AleraTokens.space4,
          ),
          child: Row(
            children: [
              Container(
                width: AleraTokens.space8,
                height: AleraTokens.space8,
                decoration: BoxDecoration(
                  color: _groupAccentColor(group.kind),
                  shape: BoxShape.circle,
                ),
              ),
              const SizedBox(width: AleraTokens.space8),
              Expanded(
                child: Text(
                  '${mobileText(context, _groupLabel(group.kind))} · ${group.entries.length}',
                  style: Theme.of(context).textTheme.titleSmall?.copyWith(
                    color: AleraTokens.foreground,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
              if (collapse)
                IconButton(
                  visualDensity: VisualDensity.compact,
                  tooltip: mobileText(
                    context,
                    isCollapsed ? 'Expand {group}' : 'Collapse {group}',
                    {'group': mobileText(context, _groupLabel(group.kind))},
                  ),
                  icon: Icon(
                    isCollapsed ? Icons.expand_more : Icons.expand_less,
                    color: AleraTokens.foregroundMuted,
                  ),
                  onPressed: toggle,
                ),
            ],
          ),
        ),
      );
    }

    Widget list() {
      final rows = <Object>[
        for (final group in groups)
          if (group.entries.isNotEmpty) ...[
            group,
            if (!_collapsed.contains(group.kind)) ...group.entries,
          ],
      ];
      final rowKeys = <Object, int>{
        for (var i = 0; i < rows.length; i++) _dashboardRowKey(rows[i]): i,
      };
      final viewKey = MobileSearchIndex.terms(query).join(' ');
      return MobileListViewport(
        key: ValueKey((widget.hostId, data.source, viewKey)),
        scope: (widget.hostId, MobileListKind.agents),
        source: data.source,
        viewKey: viewKey,
        verified: verified,
        labels: rows.length > MobileListVisitCache.maxLabels
            ? null
            : [
                for (final row in rows)
                  if (row is MobileAgentDashboardEntry)
                    MobileListLabel(title: row.workspace.name)
                  else if (row is MobileAgentDashboardGroup)
                    MobileListLabel(
                      title: mobileText(context, _groupLabel(row.kind)),
                      header: true,
                    ),
              ],
        builder: (scroll) => RefreshIndicator(
          onRefresh: refresh,
          child: CustomScrollView(
            controller: scroll,
            physics: const AlwaysScrollableScrollPhysics(),
            slivers: [
              SliverList.builder(
                findChildIndexCallback: (key) =>
                    key is ValueKey ? rowKeys[key.value] : null,
                itemCount: rows.isEmpty ? 1 : rows.length,
                itemBuilder: (context, index) {
                  if (rows.isEmpty) return empty();
                  return switch (rows[index]) {
                    MobileAgentDashboardGroup group => KeyedSubtree(
                      key: ValueKey(_dashboardRowKey(group)),
                      child: header(group, collapse: true),
                    ),
                    MobileAgentDashboardEntry entry => tile(entry),
                    _ => const SizedBox.shrink(),
                  };
                },
              ),
              if (!_needsYou)
                MobileOtherTerminals(
                  key: _otherTerminals,
                  hostId: widget.hostId,
                  query: query,
                  shown: {
                    if (viewKey.isEmpty)
                      for (final entry in all) entry.presence.tabId
                    else
                      for (final group in groups)
                        for (final entry in group.entries) entry.presence.tabId,
                  },
                  actions: this,
                ),
              const SliverPadding(
                padding: EdgeInsets.only(bottom: AleraTokens.space24),
              ),
            ],
          ),
        ),
      );
    }

    Widget column(MobileAgentDashboardGroup group, {bool showHeader = true}) =>
        RefreshIndicator(
          onRefresh: refresh,
          child: ListView.builder(
            key: PageStorageKey((
              widget.hostId,
              'dashboard-column',
              group.kind,
            )),
            primary: false,
            physics: const AlwaysScrollableScrollPhysics(),
            itemCount:
                (group.entries.isEmpty ? 1 : group.entries.length) +
                (showHeader ? 1 : 0),
            itemBuilder: (context, index) {
              if (showHeader && index == 0) return header(group);
              if (group.entries.isEmpty) return empty(column: true);
              return tile(group.entries[index - (showHeader ? 1 : 0)]);
            },
          ),
        );
    Widget board() => LayoutBuilder(
      builder: (context, constraints) {
        // Wide displays show independent columns. Explicit status selection on
        // phones avoids competing with the parent Host section swipe gesture.
        if (constraints.maxWidth >= 1500) {
          return Row(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final group in groups) Expanded(child: column(group)),
            ],
          );
        }
        final chosen = groups.firstWhere((group) => group.kind == _column);
        return Column(
          children: [
            Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space12,
              ),
              child: Row(
                children: [
                  IconButton(
                    tooltip: mobileText(context, 'Previous agent status'),
                    onPressed: _column.index == 0
                        ? null
                        : () => setState(
                            () => _column = WorkspaceAgentGroupKind
                                .values[_column.index - 1],
                          ),
                    icon: const Icon(Icons.chevron_left),
                  ),
                  Expanded(
                    child: DropdownButton<WorkspaceAgentGroupKind>(
                      key: const ValueKey('agent-board-status'),
                      isExpanded: true,
                      value: _column,
                      items: [
                        for (final group in groups)
                          DropdownMenuItem(
                            value: group.kind,
                            child: Text(
                              '${mobileText(context, _groupLabel(group.kind))} · ${group.entries.length}',
                              overflow: TextOverflow.ellipsis,
                            ),
                          ),
                      ],
                      onChanged: (kind) {
                        if (kind != null) setState(() => _column = kind);
                      },
                    ),
                  ),
                  IconButton(
                    tooltip: mobileText(context, 'Next agent status'),
                    onPressed:
                        _column.index ==
                            WorkspaceAgentGroupKind.values.length - 1
                        ? null
                        : () => setState(
                            () => _column = WorkspaceAgentGroupKind
                                .values[_column.index + 1],
                          ),
                    icon: const Icon(Icons.chevron_right),
                  ),
                ],
              ),
            ),
            Expanded(child: column(chosen, showHeader: false)),
          ],
        );
      },
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(
            AleraTokens.space12,
            0,
            AleraTokens.space8,
            AleraTokens.space4,
          ),
          child: Row(
            children: [
              Expanded(
                child: Wrap(
                  spacing: AleraTokens.space8,
                  runSpacing: AleraTokens.space4,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    FilterChip(
                      key: const ValueKey('dashboard-needs-you'),
                      visualDensity: VisualDensity.compact,
                      showCheckmark: false,
                      selected: _needsYou,
                      side: BorderSide(
                        color: _needsYou
                            ? Theme.of(context).colorScheme.primary
                            : needsReviewCount > 0
                            ? AleraTokens.warning.withValues(alpha: 0.6)
                            : AleraTokens.border,
                      ),
                      label: MobileText(
                        'Needs You ({count})',
                        values: {'count': needsReviewCount},
                      ),
                      onSelected: (selected) => setState(() {
                        _needsYou = selected;
                        _collapsed.clear();
                        if (selected) {
                          _column =
                              all
                                  .where((entry) => entry.needsReview)
                                  .firstOrNull
                                  ?.kind ??
                              WorkspaceAgentGroupKind.waiting;
                        }
                      }),
                    ),
                    if (_view.hiddenCount > 0 || _showHidden)
                      FilterChip(
                        key: const ValueKey('dashboard-show-hidden'),
                        visualDensity: VisualDensity.compact,
                        showCheckmark: false,
                        selected: _showHidden,
                        label: MobileText(
                          'Hidden ({count})',
                          values: {'count': _view.hiddenCount},
                        ),
                        onSelected: (selected) =>
                            setState(() => _showHidden = selected),
                      ),
                  ],
                ),
              ),
              Container(
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space8,
                  vertical: AleraTokens.space4,
                ),
                decoration: BoxDecoration(
                  color: AleraTokens.surfaceVariant,
                  borderRadius: BorderRadius.circular(AleraTokens.radiusPill),
                  border: Border.all(color: AleraTokens.borderSubtle),
                ),
                child: Text(
                  '$total / ${all.length}',
                  style: Theme.of(context).textTheme.labelSmall?.copyWith(
                    color: AleraTokens.foregroundMuted,
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
              if (activity != null)
                IconButton(
                  visualDensity: VisualDensity.compact,
                  tooltip: mobileText(context, 'Show Activity List'),
                  icon: const Icon(Icons.dynamic_feed_outlined),
                  onPressed: () => setState(() => _dashboard = false),
                ),
              IconButton(
                visualDensity: VisualDensity.compact,
                tooltip: mobileText(
                  context,
                  _board ? 'Grouped list' : 'Status board',
                ),
                icon: Icon(
                  _board
                      ? Icons.view_list_outlined
                      : Icons.view_kanban_outlined,
                ),
                onPressed: () => setState(() {
                  _board = !_board;
                  if (_board) {
                    _column =
                        groups
                            .where((group) => group.entries.isNotEmpty)
                            .firstOrNull
                            ?.kind ??
                        WorkspaceAgentGroupKind.waiting;
                  }
                }),
              ),
              IconButton(
                visualDensity: VisualDensity.compact,
                tooltip: mobileText(context, 'Manage agents'),
                icon: const Icon(Icons.checklist),
                onPressed: _managing || _mutating || _opening || all.isEmpty
                    ? null
                    : _manageAgents,
              ),
            ],
          ),
        ),
        if (typeOptions.isNotEmpty)
          Padding(
            padding: const EdgeInsets.fromLTRB(
              AleraTokens.space12,
              0,
              AleraTokens.space12,
              AleraTokens.space4,
            ),
            child: MobileAgentTypeFilterMenu(
              options: typeOptions,
              onToggle: typeFilter.toggle,
              onClear: typeFilter.clear,
              agentIcon: (provider, size) => AgentIdentityIcon(
                agentType: provider,
                size: size,
                showTooltip: false,
              ),
              keyPrefix: 'mobile-dashboard-type-filter',
              allAgentsLabel: mobileText(context, 'All Agents'),
              allLabel: mobileText(context, 'All'),
              countLabel: (count) =>
                  mobileText(context, '{count} Agent Types', {'count': count}),
            ),
          ),
        Expanded(
          child: total == 0 && typeFilter.isActive
              ? FilteredAgentTypesEmptyState(
                  selectedLabels: selectedTypeLabels,
                  onClear: typeFilter.clear,
                  keyPrefix: 'mobile-dashboard-type-filter',
                  message:
                      '${mobileText(context, 'No Agents match the selected types')}: ${selectedTypeLabels.join(', ')}',
                  clearLabel: mobileText(context, 'Clear Filter'),
                )
              : _board
              ? board()
              : list(),
        ),
      ],
    );
  }

  @override
  void dispose() {
    _listenedTypeFilter?.removeListener(_onTypeFilterChanged);
    _query.dispose();
    super.dispose();
  }

  void _openFeedRow(MobileAgentFeedRow row) {
    if (row.unread) {
      unawaited(
        ref
            .read(mobileAgentActivityControllerProvider(widget.hostId).notifier)
            .mark(MobileAgentActivityMark.read, [row.seenTurn]),
      );
    }
    unawaited(
      _openTab(
        workspace: row.workspace,
        tabId: row.tabId,
        presence: row.presence,
      ),
    );
  }

  Future<void> _openAgent(MobileAgentDashboardEntry entry) => _openTab(
    workspace: entry.workspace,
    tabId: entry.presence.tabId,
    presence: entry.presence,
    onOpen: () => _setRead(entry, true),
  );

  /// Without [presence] the Agent has ended and only its tab is left.
  Future<void> _openTab({
    required WorkspaceSummary workspace,
    required String tabId,
    AgentPresenceSummary? presence,
    VoidCallback? onOpen,
  }) async {
    if (_opening || _mutating) return;
    _opening = true;
    final messenger = ScaffoldMessenger.of(context);
    try {
      final client = await ref.read(
        terminalClientProvider(widget.hostId).future,
      );
      final tabs = await client.listTabs(workspace.id);
      if (presence != null) {
        requireDashboardAgentTab(tabs, presence);
      } else if (!tabs.any((tab) => tab.id == tabId)) {
        throw StateError('Tab no longer exists.');
      }
      if (!mounted || !HostSectionActivity.canNavigate(context)) return;
      onOpen?.call();
      await Navigator.of(context).push(
        MaterialPageRoute<void>(
          builder: (_) => WorkspaceTabsScreen(
            hostId: widget.hostId,
            workspace: workspace,
            initialTabId: tabId,
            initialTerminalSessionId: presence?.terminalSessionId,
            selectFallbackTab: false,
          ),
        ),
      );
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not open dashboard agent.', error, stackTrace);
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
            content: MobileText(
              'Could not open agent: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    } finally {
      _opening = false;
    }
  }

  Future<void> _closeAgent(MobileAgentDashboardEntry entry) async {
    if (_mutating || _opening) return;
    setState(() => _mutating = true);
    final messenger = ScaffoldMessenger.of(context);
    try {
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (_) => AleraConfirmDialog(
          title: mobileText(context, 'Close Agent Terminal'),
          message: mobileText(
            context,
            'Stop {agent} in {workspace} and close its terminal? Unsaved terminal work may be lost.',
            {'agent': entry.agentName, 'workspace': entry.workspace.name},
          ),
          confirmLabel: mobileText(context, 'Close Terminal'),
          cancelLabel: mobileText(context, 'Cancel'),
          destructive: true,
        ),
      );
      if (confirmed != true || !mounted) return;
      final terminal = await ref.read(
        terminalClientProvider(widget.hostId).future,
      );
      if (!mounted) return;
      final workspace = await ref.read(
        workspaceClientProvider(widget.hostId).future,
      );
      if (!mounted) return;
      await closeDashboardAgent(
        terminalClient: terminal,
        workspaceClient: workspace,
        presence: entry.presence,
      );
      if (mounted) {
        ref.invalidate(workspaceListControllerProvider(widget.hostId));
      }
      if (messenger.mounted) {
        messenger.showSnackBar(
          const SnackBar(content: MobileText('Agent terminal closed')),
        );
      }
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not close dashboard agent.', error, stackTrace);
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
            content: MobileText(
              'Could not close agent: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  Future<void> _interruptAgent(MobileAgentDashboardEntry entry) async {
    if (_mutating || _opening) return;
    setState(() => _mutating = true);
    final messenger = ScaffoldMessenger.of(context);
    try {
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (_) => AleraConfirmDialog(
          title: mobileText(context, 'Interrupt Agent'),
          message: mobileText(
            context,
            'Interrupt the current task of {agent} in {workspace}? The Terminal stays open.',
            {'agent': entry.agentName, 'workspace': entry.workspace.name},
          ),
          confirmLabel: mobileText(context, 'Interrupt'),
          cancelLabel: mobileText(context, 'Cancel'),
        ),
      );
      if (confirmed != true || !mounted) return;
      final terminal = await ref.read(
        terminalClientProvider(widget.hostId).future,
      );
      if (!mounted) return;
      await interruptDashboardAgent(
        terminalClient: terminal,
        presence: entry.presence,
      );
      if (messenger.mounted) {
        messenger.showSnackBar(
          const SnackBar(
            content: MobileText('Interrupt sent. Waiting for Agent status.'),
          ),
        );
      }
    } on Object catch (error, stackTrace) {
      _logger.warning(
        'Could not interrupt dashboard agent.',
        error,
        stackTrace,
      );
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
            content: MobileText(
              'Interrupt not confirmed: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    } finally {
      if (mounted) {
        ref.invalidate(workspaceListControllerProvider(widget.hostId));
        setState(() => _mutating = false);
      }
    }
  }

  Future<void> _launchAgent(WorkspaceListData data) async {
    if (_mutating || _opening) return;
    setState(() => _mutating = true);
    final messenger = ScaffoldMessenger.of(context);
    try {
      final client = await ref.read(
        workspaceClientProvider(widget.hostId).future,
      );
      if (!mounted) return;
      if (!client.supportsWorkspaceMutations ||
          !client.supportsIdempotentAgentProfileLaunch) {
        throw UnsupportedError(
          'Update Alera on this Host for safe agent launch.',
        );
      }
      final request = _pendingLaunch;
      if (request == null) {
        final profiles = await client.listAgentProfiles();
        if (!mounted || !HostSectionActivity.canNavigate(context)) return;
        if (profiles.isEmpty) {
          throw StateError('Create an Agent Profile on the desktop first.');
        }
        final draft = await showDashboardAgentLaunchDialog(
          context,
          data: data,
          profiles: profiles,
        );
        if (draft == null || !mounted) return;
        _pendingLaunch = draft;
      }
      final launch = await _pendingLaunch!.submit(client);
      _pendingLaunch = null;
      if (mounted) {
        ref.invalidate(workspaceListControllerProvider(widget.hostId));
      }
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
            content: Text(
              mobileText(context, 'Agent started: {name}', {
                'name': agentDisplayName(launch.agentType),
              }),
            ),
          ),
        );
      }
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not launch dashboard agent.', error, stackTrace);
      if (mounted) {
        ref.invalidate(workspaceListControllerProvider(widget.hostId));
      }
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
            content: MobileText(
              'Could not confirm launch: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  Future<void> _discardPendingLaunch() async {
    if (_mutating || _pendingLaunch == null) return;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => AleraConfirmDialog(
        title: mobileText(context, 'Discard pending launch?'),
        message: mobileText(
          context,
          'The Host may already have started the agent. Refresh and check its terminals before starting another. This only discards the retry request.',
        ),
        confirmLabel: mobileText(context, 'Discard'),
        cancelLabel: mobileText(context, 'Cancel'),
        destructive: true,
      ),
    );
    if (mounted && confirmed == true && !_mutating) {
      setState(() => _pendingLaunch = null);
    }
  }

  Future<void> _pinAgent(MobileAgentDashboardEntry entry) async {
    if (_mutating || _opening) return;
    final hostId = widget.hostId;
    final messenger = ScaffoldMessenger.of(context);
    setState(() => _mutating = true);
    try {
      final terminal = await ref.read(terminalClientProvider(hostId).future);
      if (!mounted || widget.hostId != hostId) return;
      final workspace = await ref.read(workspaceClientProvider(hostId).future);
      if (!mounted || widget.hostId != hostId) return;
      final current = _current(entry);
      if (current == null || current.isPinned != entry.isPinned) {
        throw StateError('Agent pin changed. Refresh the dashboard.');
      }
      await setDashboardAgentPinned(
        terminalClient: terminal,
        workspaceClient: workspace,
        presence: entry.presence,
        observedPinned: entry.isPinned,
        pinned: !entry.isPinned,
      );
      if (messenger.mounted) {
        messenger.showSnackBar(
          SnackBar(
            content: MobileText(
              entry.isPinned ? 'Agent unpinned' : 'Agent pinned on Host',
            ),
          ),
        );
      }
    } on Object catch (error, stackTrace) {
      _logger.warning(
        'Could not update dashboard Agent pin.',
        error,
        stackTrace,
      );
      if (messenger.mounted) {
        messenger.showSnackBar(
          const SnackBar(
            content: MobileText(
              'Pin not confirmed. Refresh before changing it again.',
            ),
          ),
        );
      }
    } finally {
      if (mounted) {
        ref.invalidate(workspaceListControllerProvider(hostId));
        setState(() => _mutating = false);
      }
    }
  }

  Future<void> _steerAgent(MobileAgentDashboardEntry entry) async {
    if (_mutating || _opening || _composingSteer || !entry.presence.canSteer) {
      return;
    }
    final hostId = widget.hostId;
    final messenger = ScaffoldMessenger.of(context);
    _composingSteer = true;
    var confirmed = false;
    try {
      String draft = '';
      final prompt = await showDialog<String>(
        context: context,
        builder: (context) => StatefulBuilder(
          builder: (context, update) => AlertDialog(
            title: const MobileText('Steer Agent'),
            content: SingleChildScrollView(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text(
                    '${entry.agentName} · ${entry.projectName} / ${entry.workspace.name}',
                  ),
                  if (entry.goal.isNotEmpty)
                    Padding(
                      padding: const EdgeInsets.only(top: AleraTokens.space8),
                      child: Text(
                        entry.goal,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: Theme.of(context).textTheme.bodySmall,
                      ),
                    ),
                  const SizedBox(height: AleraTokens.space12),
                  TextField(
                    key: const ValueKey('dashboard-steer-prompt'),
                    autofocus: true,
                    minLines: 3,
                    maxLines: 8,
                    decoration: InputDecoration(
                      labelText: mobileText(context, 'Instruction'),
                      helperText: mobileText(
                        context,
                        'Up to 4 KiB of plain text',
                      ),
                    ),
                    onChanged: (text) => update(() => draft = text),
                  ),
                  const SizedBox(height: AleraTokens.space8),
                  const MobileText(
                    'Send to this idle conversation without opening its Terminal.',
                  ),
                ],
              ),
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: const MobileText('Cancel'),
              ),
              FilledButton(
                onPressed: isValidMobileAgentInstruction(draft)
                    ? () => Navigator.pop(context, draft)
                    : null,
                child: const MobileText('Send instruction'),
              ),
            ],
          ),
        ),
      );
      if (prompt == null || !mounted || widget.hostId != hostId) return;
      confirmed = true;
      setState(() => _mutating = true);
      final terminal = await ref.read(terminalClientProvider(hostId).future);
      if (!mounted || widget.hostId != hostId) return;
      final current = _current(entry);
      if (current == null ||
          !current.presence.canSteer ||
          current.presence.agentType != entry.presence.agentType ||
          current.completionRevision != entry.completionRevision) {
        throw StateError(
          'Agent conversation or state changed. Select it again.',
        );
      }
      await steerDashboardAgent(
        terminalClient: terminal,
        presence: entry.presence,
        prompt: prompt,
      );
      if (messenger.mounted) {
        messenger.showSnackBar(
          const SnackBar(
            content: MobileText(
              'Host acknowledged instruction. Check the Agent status.',
            ),
          ),
        );
      }
    } on Object catch (error, stackTrace) {
      _logger.warning(
        'Dashboard Agent instruction not confirmed.',
        error,
        stackTrace,
      );
      if (messenger.mounted) {
        messenger.showSnackBar(
          const SnackBar(
            content: MobileText(
              'Instruction not confirmed. Inspect the Agent before sending again.',
            ),
          ),
        );
      }
    } finally {
      _composingSteer = false;
      if (mounted && confirmed) {
        ref.invalidate(workspaceListControllerProvider(hostId));
        setState(() => _mutating = false);
      }
    }
  }

  Future<void> _showContext(MobileAgentDashboardEntry entry) async {
    await Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => MobileAgentContextScreen(
          hostId: widget.hostId,
          title: entry.agentName,
          workspaceName: '${entry.projectName} / ${entry.workspace.name}',
          owner: entry.presence.contextOwner,
          initialPresence: entry.presence,
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final provider = workspaceListControllerProvider(widget.hostId);
    final snapshot = ref.watch(provider);
    final data = snapshot.value;
    final clientState = ref.watch(workspaceClientProvider(widget.hostId));
    final client = clientState is AsyncData && !clientState.isLoading
        ? clientState.value
        : null;
    final sameSource =
        data != null && client != null && identical(data.source, client);
    // What was loaded stays readable while the Host is unreachable.
    final showList = data != null;
    final unreachable = snapshot.hasError || clientState.hasError;
    final verified =
        sameSource &&
        !unreachable &&
        snapshot is AsyncData &&
        !snapshot.isLoading;
    if (!showList) {
      _indexedSnapshot = null;
      _dashboardIndex = null;
    }
    final activity = ref
        .watch(mobileAgentActivityControllerProvider(widget.hostId))
        .value;
    // Fall back to the already-resolved workspace client on first frame so
    // Steer and Interrupt capabilities do not pop in a frame later while
    // terminalClientProvider finishes its initial async projection.
    final Object? terminal =
        ref.watch(terminalClientProvider(widget.hostId)).asData?.value ??
        client;
    final canInterrupt =
        terminal is MobileVerifiedAgentInterruptClient &&
        terminal.supportsVerifiedAgentInterrupt;
    final canSteer =
        terminal is MobileVerifiedAgentSteerClient &&
        terminal.supportsVerifiedAgentSteer;
    final canPin =
        client is MobileObservedTabPinClient &&
        (client as MobileObservedTabPinClient).supportsTabPin &&
        client?.supportsWorkspaceMutations == true;
    final historyClient = clientState.value;
    final supportsHistory =
        historyClient is MobileAgentHistoryClient &&
        (historyClient as MobileAgentHistoryClient).supportsAgentHistory;
    final canLaunch =
        client?.supportsWorkspaceMutations == true &&
        client?.supportsIdempotentAgentProfileLaunch == true &&
        verified &&
        data.workspaces.any(
          (workspace) => !workspace.isArchived && workspace.status == 'active',
        );
    Future<void> refresh() async {
      try {
        ref.invalidate(provider);
        await ref.read(provider.future);
      } on Object catch (error, stackTrace) {
        _logger.warning('Could not refresh dashboard.', error, stackTrace);
      }
    }

    return Scaffold(
      appBar: AppBar(
        title: const MobileText('Agents'),
        actions: [
          if (supportsHistory)
            IconButton(
              tooltip: mobileText(context, 'Agent History'),
              icon: const Icon(Icons.history),
              onPressed: _mutating || client == null
                  ? null
                  : () => Navigator.of(context).push(
                      MaterialPageRoute<void>(
                        builder: (_) =>
                            MobileAgentHistoryScreen(hostId: widget.hostId),
                      ),
                    ),
            ),
          _NewAgentButton(
            onOpen: canOpenAgents(client) && !_mutating && !changesTabs
                ? newAgent
                : null,
            onLaunch: canLaunch && !_mutating && _pendingLaunch == null
                ? () => _launchAgent(data)
                : null,
          ),
          IconButton(
            tooltip: mobileText(context, 'Refresh agents'),
            onPressed: snapshot.isLoading ? null : refresh,
            icon: const Icon(AleraIcons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: Stack(
          children: [
            Column(
              children: [
                if (_pendingLaunch != null)
                  MaterialBanner(
                    content: const MobileText(
                      'Launch not yet confirmed. Retry the same request or discard it after checking the Host.',
                    ),
                    actions: [
                      TextButton(
                        onPressed: _mutating || !canLaunch
                            ? null
                            : () => _launchAgent(data),
                        child: const MobileText('Retry'),
                      ),
                      TextButton(
                        onPressed: _mutating ? null : _discardPendingLaunch,
                        child: const MobileText('Discard'),
                      ),
                    ],
                  ),
                Padding(
                  padding: const EdgeInsets.fromLTRB(
                    AleraTokens.space12,
                    AleraTokens.space12,
                    AleraTokens.space12,
                    AleraTokens.space8,
                  ),
                  child: AleraSearchField(
                    controller: _query,
                    hintText: mobileText(
                      context,
                      'Search agents, terminals, projects, workspaces',
                    ),
                    dense: true,
                  ),
                ),
                Expanded(
                  child: snapshot.hasError && !showList
                      ? AleraEmptyState(
                          title: mobileText(context, 'Dashboard unavailable'),
                          message: mobileText(
                            context,
                            snapshot.error.toString(),
                          ),
                          icon: AleraIcons.cloudOff,
                          action: FilledButton(
                            onPressed: refresh,
                            child: const MobileText('Retry'),
                          ),
                        )
                      : showList
                      ? ValueListenableBuilder(
                          valueListenable: _query,
                          builder: (context, text, _) => _dashboardContent(
                            data,
                            text.text,
                            canInterrupt,
                            canSteer,
                            canPin,
                            refresh,
                            verified,
                            activity,
                          ),
                        )
                      : ValueListenableBuilder(
                          valueListenable: _query,
                          builder: (context, text, _) =>
                              MobileCachedListPreview(
                                scope: (widget.hostId, MobileListKind.agents),
                                source: client,
                                viewKey: MobileSearchIndex.terms(text.text)
                                    .join(' '),
                                fallback: const Center(
                                  child: CircularProgressIndicator(),
                                ),
                              ),
                        ),
                ),
              ],
            ),
            // Overlay progress without pushing the search bar or cards down.
            if (showList && unreachable)
              const Positioned(
                left: 0,
                right: 0,
                bottom: 0,
                child: MobileOfflineListNotice(),
              ),
            if (_mutating ||
                changesTabs ||
                (showList && !verified && !unreachable))
              const Positioned(
                top: 0,
                left: 0,
                right: 0,
                child: IgnorePointer(
                  child: LinearProgressIndicator(
                    minHeight: AleraTokens.strokeSm,
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// Opens an Agent to talk to in its terminal, or starts one with a profile and
/// a first message. A Host may offer only one of them.
class const _NewAgentButton({
  required final VoidCallback? onOpen,
  required final VoidCallback? onLaunch,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    if (onOpen == null || onLaunch == null) {
      return IconButton(
        tooltip: mobileText(context, 'New Agent'),
        onPressed: onOpen ?? onLaunch,
        icon: const Icon(Icons.add),
      );
    }
    return PopupMenuButton<VoidCallback>(
      tooltip: mobileText(context, 'New Agent'),
      icon: const Icon(Icons.add),
      onSelected: (start) => start(),
      itemBuilder: (_) => [
        PopupMenuItem(value: onOpen, child: const MobileText('Open Agent')),
        PopupMenuItem(
          value: onLaunch,
          child: const MobileText('Start Agent with Prompt'),
        ),
      ],
    );
  }
}

Object _dashboardRowKey(Object row) => switch (row) {
  MobileAgentDashboardGroup group => ('group', group.kind),
  MobileAgentDashboardEntry entry => ('agent', entry.identity),
  _ => row,
};

String _groupLabel(WorkspaceAgentGroupKind kind) => switch (kind) {
  .waiting => 'Needs Confirmation',
  .blocked => 'Blocked',
  .interrupted => 'Interrupted',
  .working => 'Working',
  .done => 'Done',
  .unknown => 'Status unknown',
};

Color _groupAccentColor(WorkspaceAgentGroupKind kind) => switch (kind) {
  .waiting => AleraTokens.warning,
  .blocked => AleraTokens.error,
  .interrupted => AleraTokens.error,
  .working => AleraTokens.warning,
  .done => AleraTokens.success,
  .unknown => AleraTokens.foregroundMuted,
};

class const _AgentDashboardTile({
  super.key,
  required final MobileAgentDashboardEntry entry,
  required final VoidCallback onTap,
  required final VoidCallback onContext,
  required final bool hidden,
  required final bool unread,
  required final bool expanded,
  required final VoidCallback onToggleHidden,
  required final VoidCallback onExpand,
  final VoidCallback? onRead,
  final VoidCallback? onClose,
  final VoidCallback? onInterrupt,
  required final bool showSteer,
  final VoidCallback? onSteer,
  required final bool showPin,
  final VoidCallback? onPin,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final presence = entry.presence;
    final summary = entry.goal;
    final progress = entry.progress;
    final timeline = presence.contextOverview?.timeline ?? const [];
    final hasDetails =
        summary.trim().isNotEmpty || progress.isNotEmpty || timeline.isNotEmpty;
    final borderColor = entry.needsReview
        ? AleraTokens.warning.withValues(alpha: 0.45)
        : unread
        ? colors.primary.withValues(alpha: 0.35)
        : AleraTokens.borderSubtle;
    final actionStyle = TextButton.styleFrom(
      visualDensity: VisualDensity.compact,
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space8,
        vertical: AleraTokens.space4,
      ),
      tapTargetSize: MaterialTapTargetSize.padded,
    );
    return Card(
      elevation: 0,
      color: AleraTokens.surface,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(AleraTokens.radiusLg),
        side: BorderSide(color: borderColor),
      ),
      margin: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space12,
        vertical: AleraTokens.space4,
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(
          AleraTokens.space12,
          AleraTokens.space4,
          AleraTokens.space8,
          AleraTokens.space8,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                Expanded(
                  child: InkWell(
                    onTap: onTap,
                    borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(
                        vertical: AleraTokens.space8,
                      ),
                      child: Row(
                        children: [
                          AgentIdentityIcon(
                            agentType: presence.agentType,
                            size: AleraTokens.space24,
                          ),
                          const SizedBox(width: AleraTokens.space8),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                Text(
                                  entry.agentName,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: theme.textTheme.titleSmall?.copyWith(
                                    color: AleraTokens.foreground,
                                    fontWeight: FontWeight.w600,
                                  ),
                                ),
                                Text(
                                  '${entry.projectName} / ${entry.workspace.name}',
                                  maxLines: 2,
                                  overflow: TextOverflow.ellipsis,
                                  style: theme.textTheme.bodySmall?.copyWith(
                                    color: AleraTokens.foregroundMuted,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
                AgentRunStateIndicator(status: presence),
                if (showPin || entry.isPinned)
                  IconButton(
                    tooltip: mobileText(
                      context,
                      entry.isPinned ? 'Unpin Agent' : 'Pin Agent to top',
                    ),
                    icon: Icon(
                      entry.isPinned ? Icons.push_pin : Icons.push_pin_outlined,
                      size: AleraTokens.space20 - AleraTokens.space2,
                    ),
                    style: IconButton.styleFrom(
                      minimumSize: const Size.square(AleraTokens.minTapTarget),
                      fixedSize: const Size.square(AleraTokens.minTapTarget),
                      visualDensity: VisualDensity.standard,
                      padding: EdgeInsets.zero,
                    ),
                    onPressed: onPin,
                  ),
                PopupMenuButton<String>(
                  tooltip: mobileText(context, 'Agent actions'),
                  onSelected: (action) {
                    switch (action) {
                      case 'open':
                        onTap();
                      case 'context':
                        onContext();
                      case 'read':
                        onRead?.call();
                      case 'hide':
                        onToggleHidden();
                      case 'interrupt':
                        onInterrupt?.call();
                      case 'close':
                        onClose?.call();
                    }
                  },
                  itemBuilder: (_) => [
                    const PopupMenuItem(
                      value: 'open',
                      child: MobileText('Open Terminal'),
                    ),
                    const PopupMenuItem(
                      value: 'context',
                      child: MobileText('View Context'),
                    ),
                    if (onRead != null)
                      PopupMenuItem(
                        value: 'read',
                        child: MobileText(
                          unread ? 'Mark as read' : 'Mark as unread',
                        ),
                      ),
                    PopupMenuItem(
                      value: 'hide',
                      child: MobileText(
                        hidden ? 'Show card' : 'Hide card (keeps running)',
                      ),
                    ),
                    if (onInterrupt != null)
                      const PopupMenuItem(
                        value: 'interrupt',
                        child: MobileText('Interrupt Agent'),
                      ),
                    PopupMenuItem(
                      value: 'close',
                      enabled: onClose != null,
                      child: const MobileText('Close Terminal'),
                    ),
                  ],
                ),
              ],
            ),
            Padding(
              padding: const EdgeInsets.only(right: AleraTokens.space4),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  if (onRead != null || hidden || entry.needsReview)
                    Padding(
                      padding: const EdgeInsets.only(
                        bottom: AleraTokens.space6,
                      ),
                      child: Wrap(
                        spacing: AleraTokens.space6,
                        runSpacing: AleraTokens.space4,
                        children: [
                          if (entry.needsReview)
                            _StatusPill(
                              label: mobileText(context, 'Needs review'),
                              foreground: AleraTokens.warning,
                              background: AleraTokens.warning.withValues(
                                alpha: 0.14,
                              ),
                            ),
                          if (onRead != null)
                            _StatusPill(
                              label: mobileText(
                                context,
                                unread ? 'Unread' : 'Read',
                              ),
                              foreground: unread
                                  ? colors.primary
                                  : AleraTokens.foregroundMuted,
                              background: unread
                                  ? AleraTokens.accentSubtle
                                  : AleraTokens.surfaceVariant,
                            ),
                          if (hidden)
                            _StatusPill(
                              label: mobileText(context, 'Hidden'),
                              foreground: AleraTokens.foregroundMuted,
                              background: AleraTokens.surfaceVariant,
                            ),
                        ],
                      ),
                    ),
                  if (summary.trim().isNotEmpty)
                    Text(
                      summary,
                      maxLines: expanded ? null : 2,
                      overflow: expanded ? null : TextOverflow.ellipsis,
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: AleraTokens.foreground,
                      ),
                    ),
                  if (progress.trim().isNotEmpty && progress != summary)
                    Padding(
                      padding: EdgeInsets.only(
                        top: summary.trim().isNotEmpty ? AleraTokens.space4 : 0,
                      ),
                      child: Text(
                        progress,
                        maxLines: expanded ? null : 2,
                        overflow: expanded ? null : TextOverflow.ellipsis,
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: AleraTokens.foregroundMuted,
                        ),
                      ),
                    ),
                  const SizedBox(height: AleraTokens.space4),
                  Wrap(
                    spacing: AleraTokens.space4,
                    runSpacing: 0,
                    children: [
                      TextButton.icon(
                        style: actionStyle,
                        onPressed: onContext,
                        icon: const Icon(
                          Icons.subject,
                          size: AleraTokens.space16,
                        ),
                        label: const MobileText('Context'),
                      ),
                      if (showSteer)
                        TextButton.icon(
                          style: actionStyle,
                          icon: const Icon(
                            Icons.edit_note,
                            size: AleraTokens.space16,
                          ),
                          label: const MobileText('Steer'),
                          onPressed: onSteer,
                        ),
                      if (hasDetails)
                        TextButton.icon(
                          key: ValueKey(('dashboard-details', entry.identity)),
                          style: actionStyle,
                          icon: Icon(
                            expanded ? Icons.expand_less : Icons.expand_more,
                            size: AleraTokens.space16,
                          ),
                          label: Text(
                            expanded
                                ? mobileText(context, 'Collapse details')
                                : timeline.isEmpty
                                ? mobileText(context, 'Expand details')
                                : mobileText(
                                    context,
                                    'Details · Timeline ({count})',
                                    {'count': timeline.length},
                                  ),
                          ),
                          onPressed: onExpand,
                        ),
                    ],
                  ),
                  if (expanded && timeline.isNotEmpty) ...[
                    const Divider(
                      height: AleraTokens.space12,
                      color: AleraTokens.borderSubtle,
                    ),
                    for (final event in timeline)
                      Container(
                        margin: const EdgeInsets.only(
                          bottom: AleraTokens.space8,
                        ),
                        padding: const EdgeInsets.only(
                          left: AleraTokens.space8,
                        ),
                        decoration: const BoxDecoration(
                          border: Border(
                            left: BorderSide(
                              color: AleraTokens.border,
                              width: AleraTokens.strokeSm,
                            ),
                          ),
                        ),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              '${mobileText(context, event.label)} · ${event.at}',
                              style: theme.textTheme.labelSmall?.copyWith(
                                color: AleraTokens.foregroundMuted,
                              ),
                            ),
                            const SizedBox(height: AleraTokens.space2),
                            Text(
                              (event.summary ?? '').trim().isNotEmpty
                                  ? event.summary!
                                  : event.text,
                              style: theme.textTheme.bodySmall?.copyWith(
                                color: AleraTokens.foreground,
                              ),
                            ),
                          ],
                        ),
                      ),
                  ],
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class const _StatusPill({
  required final String label,
  required final Color foreground,
  required final Color background,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(
        horizontal: AleraTokens.space8,
        vertical: AleraTokens.space2,
      ),
      decoration: BoxDecoration(
        color: background,
        borderRadius: BorderRadius.circular(AleraTokens.radiusPill),
      ),
      child: Text(
        label,
        style: Theme.of(context).textTheme.labelSmall
            ?.copyWith(color: foreground, fontWeight: FontWeight.w600),
      ),
    );
  }
}
