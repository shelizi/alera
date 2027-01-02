import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_agent_type_filter.dart';
import 'management_agent_type_filter_menu.dart';
import 'management_localizations.dart';
import 'management_room_work.dart';
import 'management_rooms_controller.dart';

/// Where a card is on the board.
enum ManagementRoomColumn {
  queued('Queued'),
  inProgress('In Progress'),
  toCheck('To Check'),
  done('Done');

  ManagementRoomColumn(this.label);
  final String label;

  static ManagementRoomColumn of(ManagementAssignmentState state) =>
      switch (state) {
        ManagementAssignmentState.preparing => queued,
        ManagementAssignmentState.reported => toCheck,
        ManagementAssignmentState.accepted ||
        ManagementAssignmentState.failed ||
        ManagementAssignmentState.stopped ||
        ManagementAssignmentState.lost => done,
        _ => inProgress,
      };
}

/// All work of the projects shown, in place of the messages.
class ManagementRoomBoard extends StatefulWidget {
  const ManagementRoomBoard({
    super.key,
    required this.rooms,
    required this.touch,
    required this.work,
    required this.onClose,
    this.agentIcon,
    this.canonicalAgentId,
    this.agentDisplayName,
    this.agentTypeFilter,
  });
  final ManagementRoomsController rooms;
  final bool touch;
  final ManagementRoomWork Function(ManagementAssignment item) work;
  final VoidCallback onClose;
  final Widget Function(String provider, double size)? agentIcon;
  final String Function(String agentType)? canonicalAgentId;
  final String Function(String agentType)? agentDisplayName;
  final AgentTypeFilterController? agentTypeFilter;

  @override
  State<ManagementRoomBoard> createState() => _ManagementRoomBoardState();
}

class _ManagementRoomBoardState extends State<ManagementRoomBoard> {
  List<ManagementAssignment>? _items;
  bool _failed = false;
  bool _loading = false;
  (int, String?)? _shown;
  Timer? _next;

  /// A phone has the finished work folded away until it is asked for.
  bool _doneOpen = false;
  AgentTypeFilterController? _ownedFilter;

  ManagementRoomsController get _rooms => widget.rooms;
  AgentTypeFilterController get _filter =>
      widget.agentTypeFilter ?? (_ownedFilter ??= AgentTypeFilterController());
  (int, String?) get _wanted => (_rooms.revision, _rooms.project);

  @override
  void initState() {
    super.initState();
    _rooms.addListener(_changed);
    _filter.addListener(_filterChanged);
    unawaited(_filter.load());
    unawaited(_load());
  }

  @override
  void didUpdateWidget(ManagementRoomBoard old) {
    super.didUpdateWidget(old);
    if (!identical(old.agentTypeFilter, widget.agentTypeFilter)) {
      (old.agentTypeFilter ?? _ownedFilter)?.removeListener(_filterChanged);
      _filter.addListener(_filterChanged);
      unawaited(_filter.load());
    }
    if (identical(old.rooms, widget.rooms)) return;
    old.rooms.removeListener(_changed);
    _rooms.addListener(_changed);
    _items = null;
    unawaited(_load());
  }

  @override
  void dispose() {
    _rooms.removeListener(_changed);
    (widget.agentTypeFilter ?? _ownedFilter)?.removeListener(_filterChanged);
    _ownedFilter?.dispose();
    _next?.cancel();
    super.dispose();
  }

  void _filterChanged() {
    if (mounted) setState(() {});
  }

  void _changed() {
    if (_shown == _wanted) return;
    if (_shown?.$2 != _rooms.project) {
      unawaited(_load());
    } else {
      // Every word of an Agent is a change, but most say nothing about work.
      _next ??= Timer(Duration(seconds: widget.touch ? 3 : 1), _load);
    }
  }

  Future<void> _load() async {
    _next?.cancel();
    _next = null;
    if (_loading) return;
    _loading = true;
    final wanted = _shown = _wanted;
    final rooms = _rooms;
    List<ManagementAssignment>? items;
    try {
      items = await rooms.client.roomBoard(
        projectId: rooms.showsAll ? null : rooms.project,
      );
    } catch (_) {
      // What was read before stays.
    }
    _loading = false;
    if (!mounted) return;
    if (!identical(rooms, _rooms) || wanted.$2 != _rooms.project) {
      return _load();
    }
    setState(() {
      _failed = items == null;
      _items = items ?? _items;
    });
    // It may have changed again meanwhile.
    _changed();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scoped = [
      for (final item in _items ?? const <ManagementAssignment>[])
        if (_rooms.worktree == null || item.workspaceId == _rooms.worktree)
          item,
    ];
    final options = buildAgentTypeFilterOptions(
      rawTypes: [for (final item in scoped) item.agentType],
      selected: _filter.selected,
      canonical: widget.canonicalAgentId,
      // No program of this computer names an external Agent.
      labelForKey: (key) => key == 'external'
          ? managementText(context, 'External Agent')
          : resolveAgentFilterLabel(
              context,
              key,
              displayName: widget.agentDisplayName,
            ),
    );
    final items = [
      for (final item in scoped)
        if (_filter.matches(item.agentType, canonical: widget.canonicalAgentId))
          item,
    ];
    final selectedLabels = [
      for (final option in options)
        if (option.selected) option.label,
    ];
    final filteredEmpty = _items != null && items.isEmpty && _filter.isActive;
    final columns = [
      for (final column in ManagementRoomColumn.values)
        (
          column,
          [
            for (final item in items)
              if (ManagementRoomColumn.of(item.state) == column)
                Padding(
                  key: ValueKey('management-room-card-${item.id}'),
                  padding: const EdgeInsets.only(bottom: 8),
                  child: ManagementRoomWorkCard(
                    work: widget.work(item),
                    touch: widget.touch,
                  ),
                ),
          ],
        ),
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        ManagementRoomPanelHeader(title: 'Board', onClose: widget.onClose),
        if (_items != null && options.isNotEmpty)
          Padding(
            padding: const EdgeInsets.fromLTRB(12, 0, 12, 6),
            child: LayoutBuilder(
              builder: (context, size) => _typeFilter(
                context,
                options,
                menu: widget.touch && size.maxWidth < 676,
              ),
            ),
          ),
        Expanded(
          child: _items == null
              ? Center(
                  child: ManagementText(
                    _failed
                        ? 'The board could not be loaded. Try again.'
                        : 'Loading…',
                    style: theme.textTheme.bodySmall,
                  ),
                )
              : filteredEmpty
              ? FilteredAgentTypesEmptyState(
                  selectedLabels: selectedLabels,
                  onClear: _filter.clear,
                  keyPrefix: 'management-room-agent-filter',
                )
              : LayoutBuilder(
                  builder: (context, size) =>
                      size.maxWidth < 700 && widget.touch
                      ? _phoneSections(context, columns, items)
                      : size.maxWidth < 700
                      ? ListView(
                          key: const Key('management-room-board-sections'),
                          padding: const EdgeInsets.fromLTRB(12, 0, 12, 12),
                          children: [
                            for (final (column, cards) in columns) ...[
                              _title(context, column, cards.length),
                              if (cards.isEmpty && _filter.isActive)
                                _emptyColumnHint(context)
                              else
                                ...cards,
                            ],
                          ],
                        )
                      : Row(
                          key: const Key('management-room-board-columns'),
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            for (final (column, cards) in columns)
                              Expanded(
                                child: Column(
                                  crossAxisAlignment:
                                      CrossAxisAlignment.stretch,
                                  children: [
                                    Padding(
                                      padding: const EdgeInsets.symmetric(
                                        horizontal: 8,
                                      ),
                                      child: _title(
                                        context,
                                        column,
                                        cards.length,
                                      ),
                                    ),
                                    Expanded(
                                      child: cards.isEmpty && _filter.isActive
                                          ? Padding(
                                              padding: const EdgeInsets.all(8),
                                              child: _emptyColumnHint(context),
                                            )
                                          : ListView(
                                              primary: false,
                                              padding:
                                                  const EdgeInsets.symmetric(
                                                    horizontal: 6,
                                                  ),
                                              children: cards,
                                            ),
                                    ),
                                  ],
                                ),
                              ),
                          ],
                        ),
                ),
        ),
      ],
    );
  }

  /// What waits for a check comes first, and finished work only as a count,
  /// which also says what of it went wrong.
  Widget _phoneSections(
    BuildContext context,
    List<(ManagementRoomColumn, List<Widget>)> columns,
    List<ManagementAssignment> items,
  ) {
    final failed = items
        .where(
          (item) =>
              item.state == ManagementAssignmentState.failed ||
              item.state == ManagementAssignmentState.lost,
        )
        .length;
    return ListView(
      key: const Key('management-room-board-sections'),
      padding: const EdgeInsets.fromLTRB(12, 0, 12, 12),
      children: [
        for (final (column, cards) in [
          ...columns.where((it) => it.$1 == ManagementRoomColumn.toCheck),
          ...columns.where((it) => it.$1 != ManagementRoomColumn.toCheck),
        ])
          if (column == ManagementRoomColumn.done) ...[
            _doneTitle(context, cards.length, failed),
            if (_doneOpen) ...cards,
            if (cards.isEmpty && _filter.isActive) _emptyColumnHint(context),
          ] else ...[
            _title(context, column, cards.length),
            if (cards.isEmpty && _filter.isActive)
              _emptyColumnHint(context)
            else
              ...cards,
          ],
      ],
    );
  }

  Widget _doneTitle(BuildContext context, int count, int failed) {
    final theme = Theme.of(context);
    return Semantics(
      button: true,
      expanded: _doneOpen,
      child: InkWell(
        key: const Key('management-room-board-done'),
        borderRadius: BorderRadius.circular(4),
        onTap: () => setState(() => _doneOpen = !_doneOpen),
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 44),
          child: Row(
            children: [
              _title(context, ManagementRoomColumn.done, count),
              if (failed > 0) ...[
                const SizedBox(width: 8),
                Flexible(
                  child: ManagementText(
                    '{count} failed',
                    values: {'count': failed},
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: theme.colorScheme.error,
                    ),
                  ),
                ),
              ],
              const Spacer(),
              Icon(
                _doneOpen ? Icons.expand_less : Icons.expand_more,
                size: 18,
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ],
          ),
        ),
      ),
    );
  }

  /// A phone has no room for a row of chips, so it gets one dropdown.
  Widget _typeFilter(
    BuildContext context,
    List<AgentTypeFilterOption> options, {
    required bool menu,
  }) => menu
      ? AgentTypeFilterMenu(
          options: options,
          onToggle: _filter.toggle,
          onClear: _filter.clear,
          agentIcon: widget.agentIcon,
          keyPrefix: 'management-room-agent-filter',
          allAgentsLabel: managementText(context, 'All Agents'),
          allLabel: managementText(context, 'All'),
          countLabel: (count) =>
              managementText(context, '{count} Agent Types', {'count': count}),
        )
      : AgentTypeFilterBar(
          options: options,
          onToggle: _filter.toggle,
          onClear: _filter.clear,
          agentIcon: widget.agentIcon,
          keyPrefix: 'management-room-agent-filter',
        );

  Widget _emptyColumnHint(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 4),
    child: ManagementText(
      'No matching items',
      style: Theme.of(context).textTheme.bodySmall
          ?.copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant),
    ),
  );

  Widget _title(BuildContext context, ManagementRoomColumn column, int count) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 8),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Flexible(
            child: ManagementText(
              column.label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.labelLarge,
            ),
          ),
          const SizedBox(width: 6),
          Text(
            '$count',
            style: theme.textTheme.bodySmall?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
        ],
      ),
    );
  }
}

/// Names what is shown in place of the messages, and leads back to them.
class ManagementRoomPanelHeader extends StatelessWidget {
  const ManagementRoomPanelHeader({
    super.key,
    required this.title,
    required this.onClose,
    this.leads = false,
  });
  final String title;
  final VoidCallback onClose;

  /// Whether the way back is an arrow at the start, large enough for a finger.
  final bool leads;

  @override
  Widget build(BuildContext context) => Padding(
    padding: leads
        ? const EdgeInsets.only(right: 12)
        : const EdgeInsets.fromLTRB(12, 4, 6, 0),
    child: Row(
      children: [
        if (leads) _back(context),
        Expanded(
          child: ManagementText(
            title,
            style: Theme.of(context).textTheme.titleSmall,
          ),
        ),
        if (!leads) _back(context),
      ],
    ),
  );

  Widget _back(BuildContext context) => IconButton(
    key: const Key('management-room-panel-close'),
    tooltip: managementText(context, 'Back to Messages'),
    visualDensity: leads ? null : VisualDensity.compact,
    iconSize: leads ? 20 : 16,
    constraints: leads
        ? const BoxConstraints.tightFor(width: 48, height: 48)
        : null,
    onPressed: onClose,
    icon: Icon(leads ? Icons.arrow_back : Icons.close),
  );
}
