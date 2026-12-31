import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/badges/alera_badge.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera/src/design_system/feedback/alera_status_dot.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera/src/features/agent_profiles/domain/agent_descriptor_registry.dart';
import 'package:alera/src/features/agent_status/application/agent_activity_controller.dart';
import 'package:alera/src/features/agent_status/domain/agent_activity.dart';
import 'package:alera/src/features/agent_status/presentation/agent_identity_icon.dart';
import 'package:alera/src/features/management_agent/application/management_open_agents.dart';
import 'package:alera/src/features/management_agent/presentation/management_agent_link.dart';
import 'package:alera/src/features/management_agent/presentation/management_chat_platform.dart';
import 'package:alera/src/features/workbench/application/agent_feed_projection.dart';
import 'package:alera/src/features/workbench/application/agent_type_filter_provider.dart';
import 'package:alera/src/features/workbench/application/global_agent_dashboard_navigation.dart';
import 'package:alera/src/features/workbench/application/global_agent_live_projection.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/presentation/git_history_relative_time.dart';
import 'package:alera_management_ui/alera_management_ui.dart'
    show
        AgentTypeFilterBar,
        AgentTypeFilterController,
        FilteredAgentTypesEmptyState,
        buildAgentTypeFilterOptions,
        managementText,
        resolveAgentFilterLabel;
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Every Agent of every project, one row each, whoever started it.
class const AgentFeedPanel({
  super.key,
  required final String query,
  final AgentTypeFilterController? typeFilter,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<AgentFeedPanel> createState() => _AgentFeedPanelState();
}

class _AgentFeedPanelState extends ConsumerState<AgentFeedPanel> {
  /// One clock for all rows. A hidden window draws no frame for it.
  late final Timer _clock;
  String _projectId = '';
  bool _unreadOnly = false;
  AgentTypeFilterController? _listenedFilter;

  AgentTypeFilterController get _filter =>
      widget.typeFilter ?? ref.read(agentTypeFilterProvider).controller;

  @override
  void initState() {
    super.initState();
    _clock = Timer.periodic(const Duration(minutes: 1), (_) => setState(() {}));
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) unawaited(_filter.load());
    });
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
    AgentActivityMark mark,
    Iterable<AgentFeedRow> rows,
  ) async {
    final saved = await ref.read(agentActivityControllerProvider.notifier).mark(
      mark,
      [
        for (final row in rows)
          if (row.entry case final entry?)
            (tabId: entry.tabId, finishedAt: entry.finishedAt),
      ],
    );
    if (saved || !mounted) return;
    AleraToast.show(
      context,
      message: context.tr('Could not save the change. Try again.'),
      tone: .error,
    );
  }

  Future<void> _open(AgentFeedRow row) async {
    final workbench = ref.read(workbenchControllerProvider);
    if (!workbench
        .tabsFor(row.workspace.id)
        .any((tab) => tab.id == row.tab.id)) {
      return;
    }
    final navigation = ref.read(
      globalAgentDashboardNavigationProvider.notifier,
    );
    if (row.unread) unawaited(_mark(AgentActivityMark.read, [row]));
    await ref
        .read(workbenchControllerProvider.notifier)
        .selectWorkspaceTab(workspaceId: row.workspace.id, tabId: row.tab.id);
    navigation.close();
  }

  Future<void> _showMenu(AgentFeedRow row, Offset position) async {
    final overlay =
        Overlay.of(context).context.findRenderObject()! as RenderBox;
    final agents = ref.read(managementOpenAgentsProvider);
    final agent = agents?.of(row.tab.id);
    final chatLabel = managementAgentLinkLabel(context, agent);
    final action = await showMenu<AgentActivityMark?>(
      context: context,
      position: RelativeRect.fromRect(
        position & Size.zero,
        Offset.zero & overlay.size,
      ),
      items: [
        if (row.entry != null)
          PopupMenuItem(
            value: row.unread ? AgentActivityMark.read : .unread,
            child: Text(
              context.tr(row.unread ? 'Mark as Read' : 'Mark as Unread'),
            ),
          ),
        PopupMenuItem(
          enabled: row.clearable,
          value: AgentActivityMark.clear,
          child: Text(context.tr('Clear')),
        ),
        if (chatLabel != null)
          PopupMenuItem(
            onTap: () => unawaited(
              toggleManagementAgentLink(this.context, agents!, agent!),
            ),
            child: Text(chatLabel),
          ),
      ],
    );
    if (action != null && mounted) await _mark(action, [row]);
  }

  @override
  Widget build(BuildContext context) {
    final agents = ref.watch(managementOpenAgentsProvider);
    final AgentTypeFilterController filter =
        widget.typeFilter ?? ref.watch(agentTypeFilterProvider).controller;
    _bindFilter(filter);
    final all = ref.watch(agentFeedRowsProvider) ?? const <AgentFeedRow>[];
    final projects = {for (final row in all) row.project.id: row.project.name};
    final projectId = projects.containsKey(_projectId) ? _projectId : '';
    final terms = globalAgentSearchTerms(widget.query);
    final scoped = [
      for (final row in all)
        if ((projectId.isEmpty || row.project.id == projectId) &&
            (!_unreadOnly || row.wantsAttention) &&
            row.matches(terms))
          row,
    ];
    final options = buildAgentTypeFilterOptions(
      rawTypes: [for (final row in scoped) row.agentType.key],
      selected: filter.selected,
      canonical: canonicalAgentKey,
      labelForKey: (key) => resolveAgentFilterLabel(
        context,
        key,
        displayName: (id) => agentDescriptorForKey(id)?.displayName ?? id,
      ),
    );
    final rows = [
      for (final row in scoped)
        if (filter.matches(row.agentType.key, canonical: canonicalAgentKey))
          row,
    ];
    final selectedLabels = [
      for (final option in options)
        if (option.selected) option.label,
    ];
    final unread = rows.where((row) => row.unread && row.entry != null);
    final clearable = rows.where((row) => row.clearable);
    final items = <Object>[];
    for (final row in rows) {
      if (items.isEmpty || (items.last as AgentFeedRow).group != row.group) {
        items.add(row.group);
      }
      items.add(row);
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Wrap(
          spacing: AleraTokens.space8,
          runSpacing: AleraTokens.space4,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            SizedBox(
              width: AleraTokens.contextMenuWidth,
              child: AleraDropdownField<String>(
                key: const Key('agent-feed-project'),
                value: projectId,
                entries: [
                  const AleraDropdownFieldEntry(
                    value: '',
                    label: 'All Projects',
                  ),
                  for (final MapEntry(:key, :value) in projects.entries)
                    AleraDropdownFieldEntry(
                      value: key,
                      label: value,
                      localizeLabel: false,
                    ),
                ],
                onChanged: (id) => setState(() => _projectId = id),
              ),
            ),
            FilterChip(
              visualDensity: VisualDensity.compact,
              showCheckmark: false,
              selected: _unreadOnly,
              label: Text(context.tr('Unread Only')),
              onSelected: (value) => setState(() => _unreadOnly = value),
            ),
            TextButton(
              onPressed: unread.isEmpty
                  ? null
                  : () => _mark(AgentActivityMark.read, unread.toList()),
              child: Text(context.tr('Mark All as Read')),
            ),
            TextButton(
              onPressed: clearable.isEmpty
                  ? null
                  : () => _mark(AgentActivityMark.clear, clearable.toList()),
              child: Text(context.tr('Clear Finished')),
            ),
          ],
        ),
        if (options.isNotEmpty) ...[
          const SizedBox(height: AleraTokens.space4),
          AgentTypeFilterBar(
            options: options,
            onToggle: filter.toggle,
            onClear: filter.clear,
            agentIcon: managementAgentIcon,
            keyPrefix: 'agent-feed-type-filter',
            clearLabel: context.tr('Clear Filter'),
          ),
        ],
        const SizedBox(height: AleraTokens.space8),
        Expanded(
          child: items.isEmpty
              ? filter.isActive
                    ? FilteredAgentTypesEmptyState(
                        selectedLabels: selectedLabels,
                        onClear: filter.clear,
                        keyPrefix: 'agent-feed-type-filter',
                        message:
                            '${context.tr('No Agents match the selected types')}: ${selectedLabels.join(', ')}',
                        clearLabel: context.tr('Clear Filter'),
                      )
                    : AleraEmptyState(
                        message: all.isEmpty
                            ? 'No Agent activity yet.'
                            : 'No Agents match.',
                      )
              : ListView.builder(
                  key: const PageStorageKey('agent-feed'),
                  itemCount: items.length,
                  itemBuilder: (context, index) => switch (items[index]) {
                    final AgentFeedGroup group => _GroupHeader(
                      group: group,
                      count: rows.where((row) => row.group == group).length,
                    ),
                    final AgentFeedRow row => ListenableBuilder(
                      key: ValueKey(row.tab.id),
                      listenable: agents ?? const AlwaysStoppedAnimation(0),
                      builder: (context, _) => _FeedRow(
                        row: row,
                        inChat: agents?.of(row.tab.id)?.followed ?? false,
                        onOpen: () => unawaited(_open(row)),
                        onMenu: (position) =>
                            unawaited(_showMenu(row, position)),
                      ),
                    ),
                    _ => const SizedBox.shrink(),
                  },
                ),
        ),
      ],
    );
  }
}

class const _GroupHeader({
  required final AgentFeedGroup group,
  required final int count,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(
      AleraTokens.space8,
      AleraTokens.space12,
      AleraTokens.space8,
      AleraTokens.space4,
    ),
    child: Text(
      '${context.tr(group.label)} ($count)',
      style: Theme.of(context).textTheme.labelMedium
          ?.copyWith(color: AleraTokens.foregroundMuted),
    ),
  );
}

class const _FeedRow({
  required final AgentFeedRow row,
  required final bool inChat,
  required final VoidCallback onOpen,
  required final ValueChanged<Offset> onMenu,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context).textTheme;
    final muted = theme.bodySmall?.copyWith(color: AleraTokens.foregroundMuted);
    final wants = row.wantsAttention;
    return Material(
      color: Colors.transparent,
      child: InkWell(
        onTap: onOpen,
        onSecondaryTapUp: (details) => onMenu(details.globalPosition),
        borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
        child: Padding(
          padding: const EdgeInsets.all(AleraTokens.space8),
          child: Row(
            children: [
              SizedBox.square(
                dimension: AleraTokens.space8,
                child: wants
                    ? Semantics(
                        label: context.tr(
                          row.group == AgentFeedGroup.needsYou
                              ? 'Needs You'
                              : 'Unread',
                        ),
                        child: AleraStatusDot(
                          active: true,
                          color: row.group == AgentFeedGroup.needsYou
                              ? AleraTokens.warning
                              : AleraTokens.success,
                        ),
                      )
                    : null,
              ),
              const SizedBox(width: AleraTokens.space8),
              AgentIdentityIcon(
                agentType: row.agentType,
                size: AleraTokens.iconXl,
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
                            row.tab.title,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: wants ? theme.titleSmall : theme.bodyMedium,
                          ),
                        ),
                        if (row.entry?.assigned ?? false) ...[
                          const SizedBox(width: AleraTokens.space8),
                          AleraBadge(label: context.tr('Assigned')),
                        ],
                        if (inChat) ...[
                          const SizedBox(width: AleraTokens.space8),
                          AleraBadge(
                            label: managementText(context, 'In the Chat'),
                          ),
                        ],
                        if (row.interrupted) ...[
                          const SizedBox(width: AleraTokens.space8),
                          AleraBadge(label: context.tr('Interrupted')),
                        ],
                      ],
                    ),
                    Text(
                      '${row.project.name} / ${row.workspace.name}',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: muted,
                    ),
                    if (row.text.isNotEmpty)
                      Text(
                        row.text.replaceAll(RegExp(r'\s+'), ' '),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: muted,
                      ),
                  ],
                ),
              ),
              const SizedBox(width: AleraTokens.space12),
              Text(context.tr(gitHistoryRelativeTime(row.at)), style: muted),
              Builder(
                builder: (context) => AleraIconButton(
                  tooltip: 'More Actions',
                  icon: Icons.more_horiz,
                  onPressed: () {
                    final box = context.findRenderObject()! as RenderBox;
                    onMenu(box.localToGlobal(box.size.bottomLeft(Offset.zero)));
                  },
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
