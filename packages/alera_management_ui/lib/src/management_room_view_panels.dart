// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of 'management_room_view.dart';

typedef _TodoAction = ({
  String key,
  IconData icon,
  String label,
  VoidCallback? run,
});

extension _RoomViewPanels on _ManagementRoomViewState {
  Widget _todoRows(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final todos = _rooms.todos;
    final tasks = [
      for (final todo in todos)
        (content: todo.title, status: todo.status.trayStatus),
    ];
    Widget action(
      String key,
      IconData icon,
      String tooltip,
      VoidCallback? onPressed,
    ) => IconButton(
      key: Key(key),
      tooltip: managementText(context, tooltip),
      iconSize: 14,
      padding: EdgeInsets.zero,
      constraints: BoxConstraints.tightFor(
        width: widget.touch ? 44 : 24,
        height: widget.touch ? 44 : 24,
      ),
      style: IconButton.styleFrom(
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
        foregroundColor: colors.onSurfaceVariant,
      ),
      onPressed: onPressed,
      icon: Icon(icon),
    );
    return Padding(
      padding: const EdgeInsets.fromLTRB(8, 0, 8, 4),
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: colors.surfaceContainerHighest.withValues(alpha: 0.45),
          borderRadius: BorderRadius.circular(10),
          border: Border.all(color: colors.outlineVariant),
        ),
        child: ManagementTasksTray(
          keyPrefix: 'management-room-todos',
          title: 'Lead Todo {done}/{count}',
          tasks: tasks,
          open: true,
          onToggle: () {},
          showHeader: false,
          touch: widget.touch,
          itemDetails: (index, _) => todos[index].details,
          itemExpanded: (index, _) => _expandedTodoId == todos[index].id,
          onItemToggle: (index, _) {
            setState(() {
              final id = todos[index].id;
              _expandedTodoId = _expandedTodoId == id ? null : id;
            });
          },
          itemNote: (index, _) => _rooms.deletingTodo(todos[index].id)
              ? managementText(context, 'Deleted')
              : managementTodoNote(context, todos[index]),
          itemTrailing: _mayWrite
              ? (index, _) {
                  final todo = todos[index];
                  final done = todo.status == .completed;
                  if (_rooms.deletingTodo(todo.id)) {
                    return TextButton.icon(
                      key: Key('management-todo-undo-${todo.id}'),
                      onPressed: () => _rooms.undoDeleteTodo(todo.id),
                      style: TextButton.styleFrom(
                        minimumSize: Size(0, widget.touch ? 44 : 24),
                        padding: const EdgeInsets.symmetric(horizontal: 8),
                        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                      ),
                      icon: const Icon(Icons.undo, size: 14),
                      label: const ManagementText('Undo'),
                    );
                  }
                  final others = <_TodoAction>[
                    (
                      key: 'management-todo-up-${todo.id}',
                      icon: Icons.arrow_upward,
                      label: 'Move Up',
                      run: index > 0
                          ? () => unawaited(
                              _rooms.moveTodo(todo.id, todos[index - 1].order),
                            )
                          : null,
                    ),
                    (
                      key: 'management-todo-down-${todo.id}',
                      icon: Icons.arrow_downward,
                      label: 'Move Down',
                      run: index + 1 < todos.length
                          ? () => unawaited(
                              _rooms.moveTodo(todo.id, todos[index + 1].order),
                            )
                          : null,
                    ),
                  ];
                  final delete = (
                    key: 'management-todo-delete-${todo.id}',
                    icon: Icons.delete_outline,
                    label: 'Delete Todo',
                    run: () => _rooms.deleteTodo(todo.id),
                  );
                  final toggle = action(
                    'management-todo-toggle-${todo.id}',
                    done ? Icons.replay : Icons.check,
                    done ? 'Mark as Pending' : 'Mark as Done',
                    () => unawaited(_rooms.toggleTodoStatus(todo)),
                  );
                  // Four buttons of a finger's size would leave the title
                  // no room on a phone.
                  return ManagementOfflineHold(
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: widget.touch
                          ? [
                              toggle,
                              _moreTodoActions(context, todo.id, [
                                ...others,
                                delete,
                              ]),
                            ]
                          : [
                              for (final other in others)
                                action(
                                  other.key,
                                  other.icon,
                                  other.label,
                                  other.run,
                                ),
                              toggle,
                              // Kept apart, so a slip does not delete.
                              const SizedBox(width: 12),
                              action(
                                delete.key,
                                delete.icon,
                                delete.label,
                                delete.run,
                              ),
                            ],
                    ),
                  );
                }
              : null,
        ),
      ),
    );
  }

  Widget _moreTodoActions(
    BuildContext context,
    String todoId,
    List<_TodoAction> actions,
  ) => PopupMenuButton<VoidCallback>(
    key: Key('management-todo-more-$todoId'),
    tooltip: managementText(context, 'More Actions'),
    padding: EdgeInsets.zero,
    onSelected: (run) => run(),
    itemBuilder: (context) => [
      for (final item in actions)
        PopupMenuItem(
          key: Key(item.key),
          value: item.run,
          enabled: item.run != null,
          child: Row(
            spacing: 12,
            children: [
              Icon(item.icon, size: 16),
              Flexible(child: ManagementText(item.label)),
            ],
          ),
        ),
    ],
    child: SizedBox.square(
      dimension: 44,
      child: Icon(
        Icons.more_horiz,
        size: 16,
        color: Theme.of(context).colorScheme.onSurfaceVariant,
      ),
    ),
  );

  /// An old message may take many pages.
  Widget _progress(BuildContext context) => Padding(
    key: const Key('management-room-seeking'),
    padding: const EdgeInsets.only(left: 12),
    child: Row(
      children: [
        const SizedBox.square(
          dimension: 12,
          child: ManagementSpinner.indeterminate(size: 12, strokeWidth: 2),
        ),
        const SizedBox(width: 8),
        Expanded(
          child: ManagementText(
            'Looking for the message…',
            style: Theme.of(context).textTheme.bodySmall,
          ),
        ),
        TextButton(onPressed: _giveUp, child: const ManagementText('Cancel')),
      ],
    ),
  );

  /// Always in sight, whatever is shown.
  Widget? _approval() {
    if (!_mayWrite || !widget.canDecide) return null;
    final asked = _rooms.asked;
    if (asked == null) return null;
    final key = ValueKey('management-approval-${asked.key}');
    if (asked.lead case final lead?) {
      final approval = lead.approval!;
      return ManagementOfflineHold(
        reason: 'Connect to the host to answer this approval.',
        child: ManagementLeadApprovalCard(
          key: key,
          name: lead.name,
          approval: approval,
          count: asked.count,
          touch: widget.touch,
          onAnswer: (option) => unawaited(_rooms.decideLead(approval, option)),
        ),
      );
    }
    final item = asked.worker!;
    return ManagementOfflineHold(
      reason: 'Connect to the host to answer this approval.',
      child: ManagementRoomApprovalCard(
        key: key,
        item: item,
        approval: item.approval!,
        count: asked.count,
        touch: widget.touch,
        onAnswer: (allow) => unawaited(_rooms.decide(item, allow: allow)),
        onOpen: item.tabId == null || widget.openWorker == null
            ? null
            : () => unawaited(_openWorker(item)),
      ),
    );
  }

  Widget _panelButton(
    BuildContext context,
    _Panel panel,
    IconData icon,
    String label,
  ) {
    final open = _covered == panel;
    final size = widget.touch ? 40.0 : 28.0;
    return IconButton(
      key: ValueKey('management-room-panel-${panel.name}'),
      tooltip: panel == _Panel.search
          ? '${managementText(context, label)} (${widget.searchShortcutLabel ?? (defaultTargetPlatform == TargetPlatform.macOS ? '⌘F' : 'Ctrl+F')})'
          : managementText(context, label),
      isSelected: open,
      iconSize: 16,
      padding: EdgeInsets.zero,
      constraints: BoxConstraints.tightFor(width: size, height: size),
      style: IconButton.styleFrom(
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
        foregroundColor: open
            ? ManagementColors.working
            : Theme.of(context).colorScheme.onSurfaceVariant,
      ),
      onPressed: () => _show(open ? null : panel),
      icon: Icon(icon),
    );
  }

  bool _narrow(BoxConstraints header) => widget.touch && header.maxWidth < 330;

  Widget _header(BuildContext context) {
    final theme = Theme.of(context);
    final lead = _rooms.leadName;
    final worktrees = _rooms.worktrees;
    final chosen = _rooms.worktree;
    Widget button(IconData icon, String label) => Padding(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 4),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 14, color: theme.colorScheme.onSurfaceVariant),
          const SizedBox(width: 4),
          Flexible(
            child: Text(
              label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall,
            ),
          ),
        ],
      ),
    );
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 6),
      decoration: BoxDecoration(
        border: Border(
          bottom: BorderSide(color: theme.colorScheme.outlineVariant),
        ),
      ),
      child: LayoutBuilder(
        builder: (context, size) => Row(
          children: [
            Expanded(
              child: Row(
                children: [
                  if (widget.titled)
                    Padding(
                      padding: const EdgeInsets.symmetric(horizontal: 6),
                      child: ManagementText(
                        'Group Chat',
                        style: theme.textTheme.titleSmall,
                      ),
                    ),
                  Flexible(
                    child: ManagementProjectFilter(
                      key: const Key('management-room-project'),
                      tooltip: managementText(context, 'Show one project only'),
                      projects: [
                        for (final room in [
                          ..._rooms.rooms,
                          ..._rooms.remoteRooms,
                        ])
                          (
                            id: room.projectId,
                            name: room.name,
                            unread: room.unread,
                          ),
                      ],
                      chosen: _rooms.project ?? '',
                      touch: widget.touch,
                      onChosen: _rooms.open,
                      onPairComputer: _pairComputers,
                      child: button(
                        Icons.filter_list,
                        _rooms.ofProject(_rooms.project)?.name ??
                            managementText(context, 'All Projects'),
                      ),
                    ),
                  ),
                  if (worktrees.length > 1 || chosen != null)
                    Flexible(
                      // The value is wrapped, because a menu ignores a null choice.
                      child: PopupMenuButton<(String?,)>(
                        key: const Key('management-room-worktree'),
                        tooltip: managementText(context, 'Filter by worktree'),
                        onSelected: (choice) => _rooms.filter(choice.$1),
                        itemBuilder: (context) => [
                          PopupMenuItem(
                            value: (null,),
                            child: ManagementText('All Worktrees'),
                          ),
                          for (final worktree in worktrees.entries)
                            PopupMenuItem(
                              value: (worktree.key,),
                              child: Text(worktree.value),
                            ),
                        ],
                        child: button(
                          Icons.account_tree_outlined,
                          worktrees[chosen] ??
                              managementText(context, 'All Worktrees'),
                        ),
                      ),
                    ),
                ],
              ),
            ),
            if (_rooms.offers('search'))
              _panelButton(
                context,
                _Panel.search,
                Icons.search,
                'Search Messages',
              ),
            if (_rooms.offers('board'))
              _panelButton(
                context,
                _Panel.board,
                Icons.view_column_outlined,
                'Board',
              ),
            if (_rooms.offers('followAgents'))
              _panelButton(
                context,
                _Panel.agents,
                Icons.group_add_outlined,
                'Agents in the Chat',
              ),
            // It stays where it is while the Host is unreachable.
            if (_rooms.showsLive case final live? when _mayWrite)
              PopupMenuButton<VoidCallback>(
                key: const Key('management-room-replies'),
                enabled: widget.canControl,
                tooltip: managementText(context, 'How Replies Appear'),
                onSelected: (change) => change(),
                itemBuilder: (context) => [
                  for (final (value, title, detail) in [
                    (
                      false,
                      'Final Answers Only',
                      'Short: one message when an Agent is done.',
                    ),
                    (
                      true,
                      'Show Everything Live',
                      'Everything an Agent says appears while it works.',
                    ),
                  ])
                    CheckedPopupMenuItem(
                      checked: value == live,
                      value: () => unawaited(_rooms.setShowsLive(live: value)),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          ManagementText(title),
                          ManagementText(
                            detail,
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                        ],
                      ),
                    ),
                  if (_rooms.undoes case final undoes?) ...[
                    const PopupMenuDivider(),
                    CheckedPopupMenuItem(
                      key: const Key('management-room-undo'),
                      checked: undoes,
                      value: () =>
                          unawaited(_rooms.setUndoes(enabled: !undoes)),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          const ManagementText('Undo Sending'),
                          ManagementText(
                            'A message waits 3 seconds before it leaves.',
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ],
                ],
                child: Padding(
                  padding: const EdgeInsets.all(6),
                  child: Icon(
                    live ? Icons.stream : Icons.short_text,
                    size: 16,
                    color: live
                        ? ManagementColors.working
                        : theme.colorScheme.onSurfaceVariant,
                  ),
                ),
              ),
            ConstrainedBox(
              constraints: BoxConstraints(
                maxWidth: size.maxWidth * (_narrow(size) ? 0.25 : 0.45),
              ),
              child: Tooltip(
                message: managementText(
                  context,
                  'Gets messages that name nobody',
                ),
                child: InkWell(
                  key: const Key('management-room-lead'),
                  borderRadius: BorderRadius.circular(4),
                  onTap: widget.canControl && _rooms.canSaveLead && lead != null
                      ? () => unawaited(
                          showManagementLeadSettings(
                            context,
                            rooms: _rooms,
                          ).then((source) {
                            if (source != null && mounted) {
                              unawaited(_goTo(source));
                            }
                          }),
                        )
                      : null,
                  child: button(
                    Icons.star_outline,
                    // The star says it is the lead where the word
                    // would cut off the name of the filter.
                    _narrow(size) && lead != null
                        ? lead
                        : managementText(context, 'Lead: {name}', {
                            'name': lead ?? managementText(context, 'Nobody'),
                          }),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
