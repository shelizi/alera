import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/workbench/application/agent_activity.dart';
import 'package:alera_web/src/features/workbench/application/web_agent_type_filter_provider.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Every Agent of the Host in one list: open questions first, then what is
/// still running, then finished work.
class const AgentsPage({
  super.key,
  required final String runtimeId,
  required final void Function(String workspaceId, {String? tabId}) onOpen,

  /// Searches earlier sessions. Null when the Host cannot.
  final VoidCallback? onHistory,
  final AgentTypeFilterController? typeFilter,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<AgentsPage> createState() => _AgentsPageState();
}

class _AgentsPageState extends ConsumerState<AgentsPage> {
  static const _searchWidth = 260.0;

  /// Keeps what was typed when the layout changes.
  final _searchField = GlobalKey();

  List<String> _terms = const [];
  bool _unreadOnly = false;
  Timer? _clock;
  AgentTypeFilterController? _listenedFilter;

  @override
  void initState() {
    super.initState();
    // Keeps the ages right while nothing else changes.
    _clock = Timer.periodic(const .new(minutes: 1), (_) => setState(() {}));
  }

  @override
  void dispose() {
    _listenedFilter?.removeListener(_filterChanged);
    _clock?.cancel();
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
    final saved = await ref
        .read(agentActivityProvider(widget.runtimeId).notifier)
        .mark(mark, [for (final row in rows) ?row.entry?.turn]);
    if (!saved && mounted) {
      showError(context, StateError('The Host did not save this change.'));
    }
  }

  @override
  Widget build(BuildContext context) {
    final AgentTypeFilterController filter =
        widget.typeFilter ?? ref.watch(webAgentTypeFilterProvider);
    _bindFilter(filter);
    final all = ref.watch(agentFeedProvider(widget.runtimeId));
    final scoped = [
      for (final row in all)
        if (row.matches(_terms) && (!_unreadOnly || row.wantsAttention)) row,
    ];
    final typeOptions = buildAgentTypeFilterOptions(
      rawTypes: [for (final row in scoped) row.agentType],
      selected: filter.selected,
      canonical: canonicalAgentId,
      labelForKey: (key) => key == 'unknown'
          ? context.tr('Unknown')
          : canonicalAgentDisplayNames[key] ?? key,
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
    final finished = rows.where((row) => row.clearable);
    final items = <Object>[
      for (final (index, row) in rows.indexed) ...[
        if (index == 0 || rows[index - 1].group != row.group) row.group,
        row,
      ],
    ];
    final phone = isPhoneSized(MediaQuery.sizeOf(context));
    final search = TextField(
      key: _searchField,
      decoration: InputDecoration(
        hintText: context.tr('Search agents, workspaces and projects'),
        hintMaxLines: 1,
      ),
      onChanged: (text) => setState(
        () =>
            _terms = text.toLowerCase().split(RegExp(r'\s+'))
              ..removeWhere((term) => term.isEmpty),
      ),
    );
    final unreadOnly = FilterChip(
      label: const Tr('Unread Only'),
      visualDensity: phone ? .compact : null,
      selected: _unreadOnly,
      onSelected: (only) => setState(() => _unreadOnly = only),
    );
    final actions = <MenuEntry>[
      .new(
        label: 'Mark All as Read',
        icon: LucideIcons.checkCheck,
        onSelected: unread.isEmpty
            ? null
            : () => unawaited(_mark(.read, unread)),
      ),
      .new(
        label: 'Clear Finished',
        icon: LucideIcons.listX,
        onSelected: finished.isEmpty
            ? null
            : () => unawaited(_mark(.clear, finished)),
      ),
      if (widget.onHistory case final search?)
        .new(
          label: 'Search History',
          icon: LucideIcons.history,
          onSelected: search,
        ),
    ];
    Widget agentIcon(String provider, double size) => AgentIdentityIcon(
      agentType: provider,
      size: size,
      showTooltip: false,
      assetPackage: 'alera_mobile',
    );
    final types = typeOptions.isEmpty
        ? null
        : phone
        ? MobileAgentTypeFilterMenu(
            options: typeOptions,
            onToggle: filter.toggle,
            onClear: filter.clear,
            agentIcon: agentIcon,
            keyPrefix: 'web-agent-feed-type-filter',
            allAgentsLabel: context.tr('All Agents'),
            allLabel: context.tr('All'),
            countLabel: (count) =>
                context.tr('{count} Agent Types', {'count': count}),
          )
        : AgentTypeFilterBar(
            options: typeOptions,
            onToggle: filter.toggle,
            onClear: filter.clear,
            agentIcon: agentIcon,
            keyPrefix: 'web-agent-feed-type-filter',
            clearLabel: context.tr('Clear Filter'),
          );
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        if (phone)
          ..._phoneTools(search, actions, unreadOnly, types)
        else
          ..._wideTools(search, actions, unreadOnly, types),
        const Divider(height: 1, color: AleraTokens.borderSubtle),
        Expanded(
          child: items.isEmpty
              ? filter.isActive
                    ? FilteredAgentTypesEmptyState(
                        selectedLabels: selectedTypeLabels,
                        onClear: filter.clear,
                        keyPrefix: 'web-agent-feed-type-filter',
                        message:
                            '${context.tr('No Agents match the selected types')}: ${selectedTypeLabels.join(', ')}',
                        clearLabel: context.tr('Clear Filter'),
                      )
                    : AleraEmptyState(
                        icon: LucideIcons.bell,
                        message: all.isEmpty
                            ? context.tr('No agents are running on this Host.')
                            : context.tr('No agents match.'),
                      )
              : ListView.builder(
                  itemCount: items.length,
                  itemBuilder: (context, index) => switch (items[index]) {
                    final MobileAgentFeedGroup group => _header(group, rows),
                    final item => _row(item as MobileAgentFeedRow),
                  },
                ),
        ),
      ],
    );
  }

  /// Two rows, so the list gets the height. The page has its name along the
  /// bottom. Like the App, one row where all of it can still be read.
  List<Widget> _phoneTools(
    Widget search,
    List<MenuEntry> actions,
    Widget unreadOnly,
    Widget? types,
  ) {
    final more = Builder(
      builder: (button) => IconAction(
        tooltip: 'Agent List Actions',
        icon: LucideIcons.ellipsis,
        size: AleraWebTokens.phoneButtonSize,
        iconSize: AleraTokens.space20,
        onPressed: () => unawaited(showMenuBelow(button, actions)),
      ),
    );
    return [
      Padding(
        padding: const EdgeInsets.only(
          left: AleraTokens.space12,
          top: AleraTokens.space8,
          right: AleraTokens.space4,
          bottom: AleraTokens.space4,
        ),
        child: LayoutBuilder(
          builder: (context, constraints) {
            // The padding is part of the width of the page.
            final width =
                constraints.maxWidth + AleraTokens.space12 + AleraTokens.space4;
            if (width >= MediaQuery.textScalerOf(context).scale(560)) {
              return Row(
                spacing: AleraTokens.space6,
                children: [
                  Expanded(child: search),
                  if (types != null) Expanded(child: types),
                  unreadOnly,
                  more,
                ],
              );
            }
            return Column(
              spacing: AleraTokens.space4,
              children: [
                Row(
                  spacing: AleraTokens.space4,
                  children: [
                    Expanded(child: search),
                    more,
                  ],
                ),
                Padding(
                  padding: const EdgeInsets.only(right: AleraTokens.space8),
                  child: Row(
                    spacing: AleraTokens.space6,
                    children: [
                      if (types != null) Expanded(child: types),
                      unreadOnly,
                    ],
                  ),
                ),
              ],
            );
          },
        ),
      ),
    ];
  }

  List<Widget> _wideTools(
    Widget search,
    List<MenuEntry> actions,
    Widget unreadOnly,
    Widget? types,
  ) => [
    Container(
      height: AleraWebTokens.headerHeight,
      color: AleraTokens.surfaceVariant,
      padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space16),
      alignment: .centerLeft,
      child: Tr('Global Agents', style: Theme.of(context).textTheme.titleSmall),
    ),
    const Divider(height: 1, color: AleraTokens.borderSubtle),
    Padding(
      padding: const EdgeInsets.all(AleraTokens.space12),
      child: Wrap(
        spacing: AleraTokens.space8,
        runSpacing: AleraTokens.space8,
        crossAxisAlignment: .center,
        children: [
          SizedBox(width: _searchWidth, child: search),
          unreadOnly,
          for (final action in actions)
            TextButton.icon(
              onPressed: action.onSelected,
              icon: Icon(action.icon, size: AleraTokens.space16),
              label: Tr(action.label),
            ),
        ],
      ),
    ),
    if (types != null)
      Padding(
        padding: const EdgeInsets.fromLTRB(
          AleraTokens.space12,
          0,
          AleraTokens.space12,
          AleraTokens.space8,
        ),
        child: types,
      ),
  ];

  Widget _header(MobileAgentFeedGroup group, List<MobileAgentFeedRow> rows) =>
      Padding(
        padding: const EdgeInsets.fromLTRB(
          AleraTokens.space16,
          AleraTokens.space16,
          AleraTokens.space16,
          AleraTokens.space6,
        ),
        child: Text(
          '${context.tr(group.label)} '
          '(${rows.where((row) => row.group == group).length})',
          style: Theme.of(context).textTheme.labelMedium
              ?.copyWith(color: AleraTokens.foregroundMuted),
        ),
      );

  Widget _row(MobileAgentFeedRow row) {
    final text = Theme.of(context).textTheme;
    final muted = text.bodySmall?.copyWith(color: AleraTokens.foregroundMuted);
    final entry = row.entry;
    final menu = entry == null
        ? null
        : (Offset position) => unawaited(
            showContextMenu(context, position, [
              .new(
                label: row.unread ? 'Mark as Read' : 'Mark as Unread',
                icon: row.unread ? LucideIcons.check : LucideIcons.circleDot,
                onSelected: () =>
                    unawaited(_mark(row.unread ? .read : .unread, [row])),
              ),
              if (row.clearable)
                .new(
                  label: 'Clear',
                  icon: LucideIcons.x,
                  onSelected: () => unawaited(_mark(.clear, [row])),
                ),
            ]),
          );
    return HoldForMenu(
      key: ValueKey(row.tabId),
      onMenu: menu,
      child: GestureDetector(
        onSecondaryTapDown: menu == null
            ? null
            : (tap) => menu(tap.globalPosition),
        child: InkWell(
          onTap: () => widget.onOpen(row.workspace.id, tabId: row.tabId),
          child: Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space16,
              vertical: AleraTokens.space8,
            ),
            child: Row(
              crossAxisAlignment: .start,
              spacing: AleraTokens.space12,
              children: [
                AgentIdentityIcon(
                  agentType: row.agentType,
                  size: AleraTokens.space20,
                  assetPackage: 'alera_mobile',
                ),
                Expanded(
                  child: Column(
                    crossAxisAlignment: .start,
                    spacing: AleraTokens.space2,
                    children: [
                      Row(
                        spacing: AleraTokens.space6,
                        children: [
                          if (row.presence case final presence?)
                            AgentRunStateIndicator(
                              status: presence,
                              size: AleraTokens.iconSm,
                            ),
                          if (row.unread) const AleraStatusDot(active: true),
                          Flexible(
                            child: Text(
                              row.title,
                              overflow: .ellipsis,
                              style: text.bodyMedium?.copyWith(
                                fontWeight: row.wantsAttention ? .w600 : null,
                              ),
                            ),
                          ),
                          Flexible(
                            child: Text(
                              '${row.projectName} / ${row.workspace.name}',
                              overflow: .ellipsis,
                              style: muted,
                            ),
                          ),
                        ],
                      ),
                      if (row.text.isNotEmpty)
                        Text(
                          row.text,
                          maxLines: 2,
                          overflow: .ellipsis,
                          style: muted,
                        ),
                      if (row.interrupted)
                        Tr(
                          'Interrupted',
                          style: text.labelSmall?.copyWith(
                            color: AleraTokens.warning,
                          ),
                        ),
                    ],
                  ),
                ),
                if (row.at > 0)
                  Tr(ageLabel(row.at, DateTime.now()), style: muted),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// How long ago [microseconds] since 1970 was.
String ageLabel(int microseconds, DateTime now) {
  final age = now.difference(.fromMicrosecondsSinceEpoch(microseconds));
  return age.inMinutes < 1
      ? 'now'
      : age.inHours < 1
      ? '${age.inMinutes}m'
      : age.inDays < 1
      ? '${age.inHours}h'
      : '${age.inDays}d';
}
