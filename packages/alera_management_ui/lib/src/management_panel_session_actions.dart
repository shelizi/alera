// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of '../alera_management_ui.dart';

extension _PanelSessionActions on _ManagementAgentPanelState {
  Future<void> _create({bool chooseAgent = false, String? provider}) async {
    // Freeze the actual default provider and MCP policy in the retry ticket.
    // A failed response must never create a second conversation.
    if (!_canControl) return;
    if (_memory.pendingCreate == null) {
      final values = _mobile
          ? widget.mobileAccess!
          : managementJson((await widget.client.preferences())['preferences']);
      if (!mounted || !_canControl) return;
      var defaultProvider = values['defaultProvider'] as String?;
      ManagementJson? proposal;
      if (provider != null) {
        proposal = {
          'provider': provider,
          'title': 'New session',
          'mcpEnabled': _mobile
              ? widget.mobileAccess!['mcpEnabled'] == true
              : _mcpEnabled,
        };
      } else if (!chooseAgent) {
        if (defaultProvider == null) {
          await _loadPreferences();
          if (!mounted || !_canControl) return;
          defaultProvider = _prefProvider;
          if (defaultProvider == null) {
            final available = _providers
                .where((p) => _mobile || p['available'] == true)
                .map((p) => p['provider'])
                .whereType<String>()
                .toList();
            final current = _record?['provider'];
            defaultProvider = available.contains(current)
                ? current as String
                : available.firstOrNull;
          }
        }
        if (defaultProvider == null) {
          setState(() => _error = 'No available management Agent.');
          return;
        }
        proposal = {
          'provider': defaultProvider,
          'title': 'New session',
          'mcpEnabled': values['mcpEnabled'] == true,
        };
      } else {
        await _loadPreferences();
        if (!mounted || !_canControl) return;
        final locale = managementLocale(context);
        proposal = await showDialog<ManagementJson>(
          context: context,
          builder: (context) => ManagementLocaleScope(
            locale: locale,
            child: ManagementCreateSessionDialog(
              providers: _providers,
              defaultProvider: _prefProvider,
              mcpEnabled: _mcpEnabled,
              mcpAllowed:
                  !_mobile || widget.mobileAccess!['mcpEnabled'] == true,
            ),
          ),
        );
      }
      if (!mounted || !_canControl || proposal == null) return;
      _memory.pendingCreate = {'id': const Uuid().v4(), ...proposal};
    }
    final pending = _memory.pendingCreate!;
    final id = pending['id'] as String;
    final result = await widget.client.createSession(
      id: id,
      provider: pending['provider'] as String,
      title: pending['title'] as String,
      mcpEnabled: pending['mcpEnabled'] == true,
    );
    if (managementJson(result['record'])['id'] != id)
      throw const FormatException('Management creation identity mismatch');
    if (_memory.pendingCreate?['id'] == id) _memory.pendingCreate = null;
    if (!mounted) return;
    _listDirty = true;
    _settings = false;
    if (widget.onChoose != null) {
      _memory.sessionSummaries = [
        result,
        ..._sessions.where((row) => managementJson(row['record'])['id'] != id),
      ];
      return _select(id);
    }
    _select(id, refresh: false);
    setState(() {
      _view = result;
      _status = managementJson(result['live']);
      _sessions = [
        result,
        ..._sessions.where((row) => managementJson(row['record'])['id'] != id),
      ];
      _memory.sessionSummaries = List.of(_sessions);
    });
    if (!_touch) _draftFocus.requestFocus();
  }

  /// A chat with a view of its own stays the same chat. Its next Agent reads
  /// what was said so far.
  Future<void> _changeAgent(String provider) async {
    final id = _sessionId;
    final record = _record;
    if (id == null || record == null || record['provider'] == provider) return;
    final result = await widget.client.switchAgent(
      id: id,
      revision: record['revision'] as int,
      provider: provider,
    );
    if (managementJson(result['record'])['id'] != id)
      throw const FormatException('Management update identity mismatch');
    if (!mounted || _sessionId != id) return;
    setState(() {
      _view = result;
      _status = managementJson(result['live']);
      _preparing = null;
      _preparedId = null;
      _listDirty = true;
    });
    if (!_touch) _draftFocus.requestFocus();
    _prepareAgent();
  }

  Future<void> _editSession(ManagementJson record, String operation) async {
    if (!_canControl) return;
    final id = record['id'] as String;
    var title = record['title'] as String;
    var pinned = record['pinned'] == true;
    var archived = record['archived'] == true;
    switch (operation) {
      case 'rename':
        final locale = managementLocale(context);
        final result = await showDialog<String>(
          context: context,
          builder: (context) => ManagementLocaleScope(
            locale: locale,
            child: ManagementRenameSessionDialog(title: title),
          ),
        );
        if (!mounted || result == null) return;
        title = result;
      case 'pin':
        pinned = !pinned;
      case 'archive':
        archived = !archived;
      default:
        return;
    }
    if (!_canControl) return;
    final result = await widget.client.updateSession(
      id: id,
      revision: record['revision'] as int,
      title: title,
      pinned: pinned,
      archived: archived,
    );
    if (managementJson(result['record'])['id'] != id)
      throw const FormatException('Management update identity mismatch');
    if (mounted) _listDirty = true;
  }

  Future<void> _sessionRowMenu(String id, Offset position) async {
    if (!_fresh || !_canControl || _busy) return;
    final overlay = Navigator.of(context).overlay?.context.findRenderObject();
    if (overlay is! RenderBox) return;
    final point = overlay.globalToLocal(position);
    final row = _sessions
        .where((row) => managementJson(row['record'])['id'] == id)
        .firstOrNull;
    if (row == null) return;
    final record = managementJson(row['record']);
    final live = managementJson(row['live']);
    final archived = record['archived'] == true;
    // The Host closes an idle Agent itself before archiving.
    final inactive = const [
      'stopped',
      'failed',
      'ready',
    ].contains(live['phase']);
    final operation = await showMenu<String>(
      context: context,
      position: RelativeRect.fromSize(
        Rect.fromLTWH(point.dx, point.dy, 0, 0),
        overlay.size,
      ),
      items: [
        for (final (value, label) in [
          ('pin', record['pinned'] == true ? 'Unpin' : 'Pin'),
          ('rename', 'Rename'),
        ])
          PopupMenuItem(
            value: value,
            child: Text(managementText(context, label)),
          ),
        PopupMenuItem(
          value: 'archive',
          enabled: archived || inactive,
          child: Text(
            managementText(
              context,
              archived ? 'Restore archived session' : 'Archive',
            ),
          ),
        ),
      ],
    );
    if (!mounted || !_fresh || !_canControl || _busy || operation == null)
      return;
    final latest = _sessions
        .where((row) => managementJson(row['record'])['id'] == id)
        .firstOrNull;
    if (latest == null) return;
    final current = managementJson(latest['record']);
    if (current['revision'] != record['revision'] ||
        current['archived'] != record['archived'])
      return;
    if (operation == 'archive' &&
        !archived &&
        !const [
          'stopped',
          'failed',
          'ready',
        ].contains(managementJson(latest['live'])['phase']))
      return;
    await _run(() => _editSession(current, operation));
  }
}
