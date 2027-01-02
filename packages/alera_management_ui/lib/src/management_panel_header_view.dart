// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of '../alera_management_ui.dart';

extension _PanelHeaderView on _ManagementAgentPanelState {
  ButtonStyle get _compactIconStyle => IconButton.styleFrom(
    minimumSize: const Size(28, 28),
    padding: EdgeInsets.zero,
    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
    visualDensity: VisualDensity.standard,
  );

  ButtonStyle get _compactTextStyle => TextButton.styleFrom(
    minimumSize: const Size(0, 28),
    padding: const EdgeInsets.symmetric(horizontal: 5),
    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
    visualDensity: VisualDensity.standard,
  );

  /// A tab of Classic is named by the tab itself, so one narrow enough to show
  /// the name of the chat right below leaves out the name of the panel.
  Widget _titleRow() => LayoutBuilder(
    builder: (context, pane) {
      final titled = _touch || !widget.page || pane.maxWidth >= _twoPaneWidth;
      return Padding(
        padding: const EdgeInsets.only(left: 10, right: 2, top: 4),
        child: Row(
          children: [
            ?widget.leading,
            if (titled) ...[
              Icon(
                _touch ? Icons.support_agent : Icons.smart_toy_outlined,
                size: 18,
              ),
              const SizedBox(width: 6),
              Expanded(
                child: LayoutBuilder(
                  builder: (context, box) => Row(
                    children: [
                      ConstrainedBox(
                        constraints: BoxConstraints(
                          maxWidth: widget.openPlace == null
                              ? box.maxWidth
                              : box.maxWidth * 0.6,
                        ),
                        child: Tooltip(
                          message: managementText(context, 'Management Agent'),
                          child: ManagementText(
                            'Management Agent',
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            style: Theme.of(context).textTheme.titleMedium,
                          ),
                        ),
                      ),
                      if (widget.openPlace case final place?) ...[
                        const SizedBox(width: 12),
                        Expanded(
                          child: Align(
                            alignment: Alignment.centerLeft,
                            child: place,
                          ),
                        ),
                      ],
                    ],
                  ),
                ),
              ),
            ] else
              Expanded(
                child: Align(
                  alignment: Alignment.centerLeft,
                  child: widget.openPlace,
                ),
              ),
            _refreshButton(),
            if (!_mobile)
              IconButton(
                tooltip: managementText(context, 'Settings'),
                onPressed: _busy
                    ? null
                    : () {
                        _place.remember();
                        _place.restoring = true;
                        setState(() {
                          _settings = !_settings;
                          _showReceiptArchive = false;
                        });
                        _settingsController.invalidateProbePolling();
                        if (_settings)
                          unawaited(_run(_loadPreferences));
                        else
                          _restoreScroll();
                      },
                icon: const Icon(Icons.settings_outlined, size: 18),
              ),
            ..._panelButtons(),
            ?widget.trailing,
          ],
        ),
      );
    },
  );

  Widget _refreshButton() => IconButton(
    tooltip: managementText(context, 'Refresh'),
    onPressed: _busy
        ? null
        : () {
            _listDirty = true;
            _tailMessage = null;
            _tailSessionId = null;
            _sync.lastHistory = null;
            unawaited(_refresh());
          },
    icon: const Icon(Icons.refresh, size: 18),
  );

  List<Widget> _panelButtons() => [
    if (widget.window case final window?) ...[
      if (window.onKeepOnTop case final keep?)
        IconButton(
          key: const Key('management-keep-on-top'),
          tooltip: managementText(context, 'Keep on Top'),
          isSelected: window.keepsOnTop,
          onPressed: () => keep(!window.keepsOnTop),
          icon: const Icon(Icons.push_pin_outlined, size: 18),
          selectedIcon: const Icon(Icons.push_pin, size: 18),
        ),
      IconButton(
        key: const Key('management-move-window'),
        tooltip: managementText(context, window.floating ? 'Dock' : 'Pop Out'),
        onPressed: window.onMove,
        icon: Icon(
          window.floating
              ? Icons.call_received
              : Icons.picture_in_picture_alt_outlined,
          size: 18,
        ),
      ),
    ],
    if (widget.onToggleSize != null)
      IconButton(
        tooltip: managementText(
          context,
          widget.expanded ? 'Compact panel' : 'Expand panel',
        ),
        onPressed: widget.onToggleSize,
        icon: Icon(
          widget.expanded ? Icons.fullscreen_exit : Icons.fullscreen,
          size: 18,
        ),
      ),
    if (!widget.page)
      IconButton(
        tooltip: managementText(context, 'Collapse'),
        onPressed: widget.onClose,
        icon: const Icon(Icons.close, size: 18),
      ),
  ];

  Widget _sessionSelector({Widget? status}) {
    final title = _inRoom
        ? managementText(context, 'Group Chat')
        : _record == null
        ? managementText(context, 'Choose session')
        : managementChatName(context, _recordRow!);
    return ManagementSessionSelector(
      title: title,
      status: status,
      inRoom: _inRoom,
      touch: _touch,
      sheet: _sheet,
      leading: widget.leading,
      openPlace: widget.openPlace,
      trailing: widget.trailing,
      showSessions: _showSessions,
      waitingCount: _waiting.values.fold(
        0,
        (sum, row) => sum + row.pending + row.results,
      ),
      iconStyle: _compactIconStyle,
      textStyle: _compactTextStyle,
      onToggleSessions: _toggleSessionList,
      openInTab: _inRoom ? widget.platform.openRoom : null,
      pendingCreate: _memory.pendingCreate != null,
      onCreate: _busy || !_canControl
          ? null
          : () => unawaited(_run(() => _create())),
      showRefresh: _sheet && _showSessions,
      refreshButton: _refreshButton,
      sessionMenu: () => _sessionMenu(_record),
      panelButtons: _panelButtons,
    );
  }

  String _sessionLabel(ManagementJson row) {
    final live = managementJson(row['live']);
    final pending = live['pendingApprovals'] as int? ?? 0;
    return "${managementChatName(context, row)}${pending > 0 ? ' · ${managementText(context, '{count} pending', {'count': pending})}' : ''}";
  }

  Widget _sessionMenu(ManagementJson? record) => ManagementSessionMenu(
    record: record,
    busy: _busy,
    touch: _touch,
    listed: () => _listed,
    canControl: () => _canControl,
    pendingCreate: () => _memory.pendingCreate != null,
    fresh: () => _fresh,
    active: () => _active,
    canRead: () => _canRead,
    sessionId: () => _sessionId,
    hasReceiptArchive: () => _view['receiptArchiveVersion'] == 1,
    single: () => _single,
    canRemove: () => widget.platform.removeChat != null,
    includeArchived: () => _memory.includeArchived,
    onNewWithOptions: () => unawaited(_run(() => _create(chooseAgent: true))),
    onFind: _finder.open,
    onRemove: () => widget.platform.removeChat?.call(),
    onOperationHistory: () {
      _place.remember();
      setState(() {
        _showSessions = false;
        _showReceiptArchive = true;
      });
    },
    onToggleArchived: () {
      setState(() => _memory.includeArchived = !_memory.includeArchived);
      _listDirty = true;
      unawaited(_refresh());
    },
    onDiscardCreate: () {
      setState(() => _memory.pendingCreate = null);
      _listDirty = true;
      unawaited(_refresh());
    },
    onEdit: (operation) =>
        unawaited(_run(() => _editSession(record!, operation))),
  );

  Widget _sidebar({bool compact = false}) => ManagementChatSidebar(
    compact: compact,
    search: _search,
    sessions: _sessions,
    waitedFirst: _waitedFirst,
    waiting: _waiting,
    rooms: _rooms,
    sessionMenu: _sessionMenu(_record),
    inRoom: _inRoom,
    sessionId: _sessionId,
    touch: _touch,
    onCreate: _busy || !_canControl
        ? null
        : () => unawaited(_run(() => _create())),
    onSearchChanged: () => setState(() {}),
    onClearSearch: () => setState(_search.clear),
    onChosen: widget.onChosen,
    openRoom: _openRoom,
    onSelect: (id) => _select(id),
    onRowMenu: (id, position) => unawaited(_sessionRowMenu(id, position)),
    sessionLabel: _sessionLabel,
    phaseLabel: _phaseLabel,
  );
}
