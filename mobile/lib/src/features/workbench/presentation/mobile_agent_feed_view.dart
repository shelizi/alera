import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/badges/alera_badge.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera_mobile/src/design_system/feedback/alera_status_dot.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/core/agent_descriptors.dart';
import 'package:alera_mobile/src/features/management_agent/application/mobile_open_agents.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_agent_link.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_activity.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_activity_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_feed.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_type_filter_provider.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_search_index.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/agent_identity_icon.dart'
    hide canonicalAgentId;
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_type_filter_menu.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_existing_tab_actions.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_existing_tab_row.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_other_terminals.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Every Agent of every project on one Host, one row each, whoever started it,
/// and below them the other terminals.
class const MobileAgentFeedView({
  super.key,
  required final String hostId,
  required final String query,
  required final ValueChanged<MobileAgentFeedRow> onOpen,
  required final VoidCallback onShowDashboard,
  required final MobileExistingTabActions actions,
  required final Key otherTerminalsKey,
  required final Future<void> Function() onRefresh,
  final AgentTypeFilterController? typeFilter,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<MobileAgentFeedView> createState() =>
      _MobileAgentFeedViewState();
}

class _MobileAgentFeedViewState extends ConsumerState<MobileAgentFeedView> {
  /// One clock for the ages of all rows.
  late final Timer _clock;
  String _projectId = '';
  bool _unreadOnly = false;
  AgentTypeFilterController? _listenedFilter;

  @override
  void initState() {
    super.initState();
    _clock = Timer.periodic(const Duration(minutes: 1), (_) => setState(() {}));
  }

  @override
  void dispose() {
    _listenedFilter?.removeListener(_filterChanged);
    _clock.cancel();
    super.dispose();
  }

  void _filterChanged() {
    if (mounted) setState(() {});
  }

  void _bindFilter(AgentTypeFilterController filter) {
    if (identical(_listenedFilter, filter)) return;
    _listenedFilter?.removeListener(_filterChanged);
    _listenedFilter = filter..addListener(_filterChanged);
    unawaited(filter.load());
  }

  Future<void> _mark(
    MobileAgentActivityMark mark,
    Iterable<MobileAgentFeedRow> rows,
  ) async {
    final messenger = ScaffoldMessenger.of(context);
    final saved = await ref
        .read(mobileAgentActivityControllerProvider(widget.hostId).notifier)
        .mark(mark, [for (final row in rows) ?row.entry?.turn]);
    if (saved || !messenger.mounted) return;
    messenger.showSnackBar(
      const SnackBar(
        content: MobileText('Could not save the change. Try again.'),
      ),
    );
  }

  void _act(MobileAgentFeedRow row, Object action) =>
      unawaited(switch (action) {
        MobileTabAction.openAgent => widget.actions.openAgentInWorktree(
          row.workspace,
          projectName: row.projectName,
        ),
        MobileTabAction.close => widget.actions.closeAgentTab(
          workspace: row.workspace,
          projectName: row.projectName,
          tabId: row.tabId,
          agent: row.presence,
        ),
        _ => _mark(action as MobileAgentActivityMark, [row]),
      });

  @override
  Widget build(BuildContext context) {
    final agents = ref.watch(mobileOpenAgentsProvider(widget.hostId)).value;
    final canOpenAgent = widget.actions.canOpenAgents(
      ref.watch(workspaceClientProvider(widget.hostId)).value,
    );
    final AgentTypeFilterController filter =
        widget.typeFilter ?? ref.watch(mobileAgentTypeFilterProvider);
    _bindFilter(filter);
    final all =
        ref.watch(mobileAgentFeedRowsProvider(widget.hostId)) ??
        const <MobileAgentFeedRow>[];
    final projects = {
      for (final row in all) row.workspace.projectId: row.projectName,
    };
    final projectId = projects.containsKey(_projectId) ? _projectId : '';
    final terms = MobileSearchIndex.terms(widget.query).toList();
    final scoped = [
      for (final row in all)
        if ((projectId.isEmpty || row.workspace.projectId == projectId) &&
            (!_unreadOnly || row.wantsAttention) &&
            row.matches(terms))
          row,
    ];
    final typeOptions = buildAgentTypeFilterOptions(
      rawTypes: [for (final row in scoped) row.agentType],
      selected: filter.selected,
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
    final rows = [
      for (final row in scoped)
        if (filter.matches(row.agentType, canonical: canonicalAgentId)) row,
    ];
    final unread = rows.where((row) => row.unread && row.entry != null);
    final clearable = rows.where((row) => row.clearable);
    final items = <Object>[];
    MobileAgentFeedGroup? last;
    for (final row in rows) {
      if (last != row.group) items.add(last = row.group);
      items.add(row);
    }
    final project = AleraDropdownField<String>(
      key: const ValueKey('agent-feed-project'),
      value: projectId,
      entries: [
        AleraDropdownFieldEntry(
          value: '',
          label: mobileText(context, 'All Projects'),
        ),
        for (final MapEntry(:key, :value) in projects.entries)
          AleraDropdownFieldEntry(value: key, label: value),
      ],
      tapHeight: AleraTokens.minTapTarget,
      onChanged: (id) => setState(() => _projectId = id),
    );
    final types = typeOptions.isEmpty
        ? null
        : MobileAgentTypeFilterMenu(
            options: typeOptions,
            onToggle: filter.toggle,
            onClear: filter.clear,
            agentIcon: (provider, size) => AgentIdentityIcon(
              agentType: provider,
              size: size,
              showTooltip: false,
            ),
            keyPrefix: 'mobile-agent-feed-type-filter',
            allAgentsLabel: mobileText(context, 'All Agents'),
            allLabel: mobileText(context, 'All'),
            countLabel: (count) =>
                mobileText(context, '{count} Agent Types', {'count': count}),
          );
    final unreadOnly = FilterChip(
      key: const ValueKey('agent-feed-unread-only'),
      visualDensity: VisualDensity.compact,
      showCheckmark: false,
      selected: _unreadOnly,
      label: const MobileText('Unread Only'),
      onSelected: (value) => setState(() => _unreadOnly = value),
    );
    final buttons = <Widget>[
      IconButton(
        visualDensity: VisualDensity.compact,
        tooltip: mobileText(context, 'Show Dashboard'),
        icon: const Icon(Icons.dashboard_outlined),
        onPressed: widget.onShowDashboard,
      ),
      PopupMenuButton<MobileAgentActivityMark>(
        key: const ValueKey('agent-feed-actions'),
        tooltip: mobileText(context, 'Activity Actions'),
        onSelected: (mark) => unawaited(
          _mark(
            mark,
            (mark == MobileAgentActivityMark.read ? unread : clearable)
                .toList(),
          ),
        ),
        itemBuilder: (_) => [
          PopupMenuItem(
            value: MobileAgentActivityMark.read,
            enabled: unread.isNotEmpty,
            child: const MobileText('Mark All as Read'),
          ),
          PopupMenuItem(
            value: MobileAgentActivityMark.clear,
            enabled: clearable.isNotEmpty,
            child: const MobileText('Clear Finished'),
          ),
        ],
      ),
    ];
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
          child: LayoutBuilder(
            builder: (context, constraints) {
              const gap = SizedBox(width: AleraTokens.space8);
              // Two dropdowns and the buttons share a row only where all of
              // them can still be read.
              final oneRow =
                  types == null ||
                  constraints.maxWidth >=
                      MediaQuery.textScalerOf(context).scale(560);
              if (oneRow) {
                return Row(
                  children: [
                    Expanded(child: project),
                    if (types != null) ...[gap, Expanded(child: types)],
                    gap,
                    unreadOnly,
                    ...buttons,
                  ],
                );
              }
              return Column(
                children: [
                  Row(
                    children: [
                      Expanded(child: project),
                      gap,
                      Expanded(child: types),
                    ],
                  ),
                  Row(
                    children: [
                      Expanded(
                        child: Align(
                          alignment: Alignment.centerLeft,
                          child: unreadOnly,
                        ),
                      ),
                      ...buttons,
                    ],
                  ),
                ],
              );
            },
          ),
        ),
        Expanded(
          child: RefreshIndicator(
            onRefresh: widget.onRefresh,
            child: CustomScrollView(
              key: PageStorageKey((widget.hostId, 'agent-feed')),
              physics: const AlwaysScrollableScrollPhysics(),
              slivers: [
                SliverList.builder(
                  itemCount: items.isEmpty ? 1 : items.length,
                  itemBuilder: (context, index) => items.isEmpty
                      ? filter.isActive
                            ? FilteredAgentTypesEmptyState(
                                selectedLabels: selectedTypeLabels,
                                onClear: filter.clear,
                                keyPrefix: 'mobile-agent-feed-type-filter',
                                message:
                                    '${mobileText(context, 'No Agents match the selected types')}: ${selectedTypeLabels.join(', ')}',
                                clearLabel: mobileText(context, 'Clear Filter'),
                              )
                            : AleraEmptyState(
                                title: mobileText(
                                  context,
                                  all.isEmpty
                                      ? 'No Agent activity yet'
                                      : 'No matching agents',
                                ),
                                message: mobileText(
                                  context,
                                  all.isEmpty
                                      ? 'Open an agent terminal on the host.'
                                      : 'Change the filter or search.',
                                ),
                              )
                      : switch (items[index]) {
                          final MobileAgentFeedGroup group => _GroupHeader(
                            group: group,
                            count: rows
                                .where((row) => row.group == group)
                                .length,
                          ),
                          final MobileAgentFeedRow row => ListenableBuilder(
                            key: ValueKey(row.tabId),
                            listenable:
                                agents ?? const AlwaysStoppedAnimation(0),
                            builder: (context, _) => _FeedRow(
                              row: row,
                              agents: agents,
                              onOpen: () => widget.onOpen(row),
                              canOpenAgent: canOpenAgent,
                              onAction: widget.actions.changesTabs
                                  ? null
                                  : (action) => _act(row, action),
                            ),
                          ),
                          _ => const SizedBox.shrink(),
                        },
                ),
                // Only a finished turn can be unread.
                if (!_unreadOnly)
                  MobileOtherTerminals(
                    key: widget.otherTerminalsKey,
                    hostId: widget.hostId,
                    query: widget.query,
                    projectId: projectId,
                    // An Agent found only by its branch or its tab is listed
                    // with the others instead of nowhere.
                    shown: {
                      for (final row in terms.isEmpty ? all : rows) row.tabId,
                    },
                    actions: widget.actions,
                  ),
                const SliverPadding(
                  padding: EdgeInsets.only(bottom: AleraTokens.space24),
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

class const _GroupHeader({
  required final MobileAgentFeedGroup group,
  required final int count,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(
      AleraTokens.space12,
      AleraTokens.space12,
      AleraTokens.space12,
      AleraTokens.space4,
    ),
    child: Text(
      '${mobileText(context, group.label)} ($count)',
      style: Theme.of(context).textTheme.labelMedium
          ?.copyWith(color: AleraTokens.foregroundMuted),
    ),
  );
}

class const _FeedRow({
  required final MobileAgentFeedRow row,
  required final ManagementRoomAgents? agents,
  required final VoidCallback onOpen,
  required final bool canOpenAgent,

  /// Takes a [MobileAgentActivityMark] or a [MobileTabAction].
  required final ValueChanged<Object>? onAction,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context).textTheme;
    final muted = theme.bodySmall?.copyWith(color: AleraTokens.foregroundMuted);
    final wants = row.wantsAttention;
    final link = mobileAgentLinkItem<Object>(context, agents, row.tabId);
    final needsYou = row.group == MobileAgentFeedGroup.needsYou;
    return InkWell(
      onTap: onOpen,
      child: Padding(
        padding: const EdgeInsets.only(
          left: AleraTokens.space12,
          top: AleraTokens.space6,
          bottom: AleraTokens.space6,
        ),
        child: Row(
          children: [
            SizedBox.square(
              dimension: AleraTokens.space8,
              child: wants
                  ? Semantics(
                      label: mobileText(
                        context,
                        needsYou ? 'Needs You' : 'Unread',
                      ),
                      child: AleraStatusDot(
                        active: true,
                        color: needsYou
                            ? AleraTokens.warning
                            : AleraTokens.success,
                      ),
                    )
                  : null,
            ),
            const SizedBox(width: AleraTokens.space8),
            AgentIdentityIcon(
              agentType: row.agentType,
              size: AleraTokens.space20,
            ),
            const SizedBox(width: AleraTokens.space12),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    children: [
                      Flexible(
                        child: Text(
                          row.title,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: wants ? theme.titleSmall : theme.bodyMedium,
                        ),
                      ),
                      if (row.assigned) ...[
                        const SizedBox(width: AleraTokens.space8),
                        AleraBadge(label: mobileText(context, 'Assigned')),
                      ],
                      if (agents?.of(row.tabId)?.followed ?? false) ...[
                        const SizedBox(width: AleraTokens.space8),
                        AleraBadge(
                          label: managementText(context, 'In the Chat'),
                        ),
                      ],
                      if (row.interrupted) ...[
                        const SizedBox(width: AleraTokens.space8),
                        AleraBadge(label: mobileText(context, 'Interrupted')),
                      ],
                    ],
                  ),
                  Text(
                    [
                      '${row.projectName} / ${row.workspace.name}',
                      if (row.at > 0) _age(context, row.at),
                    ].join(' · '),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: muted,
                  ),
                  if (row.text.isNotEmpty)
                    Text(
                      row.text.replaceAll(RegExp(r'\s+'), ' '),
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: muted,
                    ),
                ],
              ),
            ),
            PopupMenuButton<Object>(
              key: ValueKey('agent-feed-row-actions-${row.tabId}'),
              tooltip: mobileText(context, 'Agent actions'),
              enabled: onAction != null,
              onSelected: onAction,
              itemBuilder: (_) => [
                if (row.entry != null)
                  PopupMenuItem(
                    value: row.unread
                        ? MobileAgentActivityMark.read
                        : MobileAgentActivityMark.unread,
                    child: MobileText(
                      row.unread ? 'Mark as read' : 'Mark as unread',
                    ),
                  ),
                if (row.clearable)
                  const PopupMenuItem(
                    value: MobileAgentActivityMark.clear,
                    child: MobileText('Clear'),
                  ),
                ?link,
                ...mobileTabActionItems(canOpenAgent: canOpenAgent),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

String _age(BuildContext context, int microseconds) {
  final age = DateTime.now().difference(
    DateTime.fromMicrosecondsSinceEpoch(microseconds),
  );
  if (age.inMinutes < 1) return mobileText(context, 'Just now');
  if (age.inHours < 1) {
    return mobileText(context, '{minutes}m Ago', {'minutes': age.inMinutes});
  }
  if (age.inDays < 1) {
    return mobileText(context, '{hours}h Ago', {'hours': age.inHours});
  }
  return mobileText(context, '{days}d Ago', {'days': age.inDays});
}
