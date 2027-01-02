part of '../alera_management_ui.dart';

extension _PanelState on _ManagementAgentPanelState {
  bool get _single => widget.onlySessionId != null;

  /// Whether all conversations are listed beside or above this one.
  bool get _listed => !_single || widget.onChoose != null;
  bool get _mobile => widget.mobileAccess != null;
  bool get _touch => widget.touch ?? _mobile;

  /// On a phone the title is given up, so its buttons share the row of the
  /// conversation and the messages get the height.
  bool get _sheet =>
      (_touch && widget.onToggleSize != null || widget.leading != null) &&
      MediaQuery.sizeOf(context).width < _twoPaneWidth;

  /// Whether this person may write at all, reachable Host or not. The composer
  /// and what was loaded stay while only the latter is missing.
  bool get _mayWrite => !_mobile || widget.mobileAccess!['canControl'] == true;
  bool get _linked => widget.connected && widget.active;
  bool get _canControl => _linked && _mayWrite;
  bool get _mayReview =>
      _mayWrite && (!_mobile || widget.mobileAccess!['canReview'] == true);

  /// What was read last still shows as it was while the Host is unreachable.
  bool get _shown => _fresh || !_linked;

  bool get _canReview =>
      _canControl && (!_mobile || widget.mobileAccess!['canReview'] == true);

  bool get _canRead =>
      widget.connected &&
      widget.active &&
      (!_mobile || widget.mobileAccess!['enabled'] == true);

  /// Whether the composer on screen already tells that the Host is away. A
  /// reason of the app's own, such as a slow network, is still shown on top.
  bool get _composerSaysOffline =>
      !widget.connected &&
      _mayWrite &&
      !_showSessions &&
      !_settings &&
      !_showReceiptArchive &&
      (_inRoom ||
          _record != null && _cache != null && _record!['archived'] != true) &&
      widget.disconnectedMessage == 'Disconnected · cached history only';

  ManagementEditingState? get _editing => _draftController.editing;

  /// Set once per turn, so the clock never jumps between two polls.
  ({String turn, DateTime at})? get _turnStarted =>
      _draftController.turnStarted;

  List<ManagementJson> get _sessions => _sync.sessions;
  set _sessions(List<ManagementJson> value) => _sync.sessions = value;
  ManagementJson get _status => _sync.status;
  set _status(ManagementJson value) => _sync.status = value;
  ManagementJson get _view => _sync.view;
  set _view(ManagementJson value) => _sync.view = value;
  bool get _refreshing => _sync.refreshing;
  set _refreshing(bool value) => _sync.refreshing = value;
  bool get _refreshAgain => _sync.refreshAgain;
  set _refreshAgain(bool value) => _sync.refreshAgain = value;
  bool get _loadingOlder => _sync.loadingOlder;
  bool get _fresh => _sync.fresh;
  set _fresh(bool value) => _sync.fresh = value;
  bool get _listLoaded => _sync.listLoaded;
  bool get _listDirty => _sync.listDirty;
  set _listDirty(bool value) => _sync.listDirty = value;
  bool get _historyCaughtUp => _sync.historyCaughtUp;
  set _historyCaughtUp(bool value) => _sync.historyCaughtUp = value;
  DateTime? get _lastList => _sync.lastList;
  String? get _error => _sync.error;
  set _error(String? value) => _sync.error = value;
  bool get _refreshFailed =>
      _error?.startsWith('Could not refresh Management Agent') == true;
  String? get _syncWarning => _sync.syncWarning;
  set _syncWarning(String? value) => _sync.syncWarning = value;
  String? get _preparedId => _sync.preparedId;
  set _preparedId(String? value) => _sync.preparedId = value;
  Future<String?>? get _preparing => _sync.preparing;
  set _preparing(Future<String?>? value) => _sync.preparing = value;

  ManagementJson? get _preferences => _settingsController.preferences;
  List<ManagementJson> get _providers => _settingsController.providers;
  String? get _prefProvider => _settingsController.prefProvider;
  set _prefProvider(String? value) => _settingsController.prefProvider = value;
  bool get _mcpEnabled => _settingsController.mcpEnabled;

  ManagementSessionMemory get _memory => widget.memory;

  ManagementSessionCache? get _cache =>
      _sessionId == null ? null : _memory.cache(_sessionId!);
  String? get _generation => _status['generation'] as String?;
  String? get _turn => _status['turnId'] as String?;

  ManagementScope? get _scope => _sessionId == null || _generation == null
      ? null
      : ManagementScope(_sessionId!, _generation!);

  ManagementJson? get _record => switch (_recordRow) {
    final row? => managementJson(row['record']),
    null => null,
  };

  ManagementJson? get _recordRow {
    if (_view['record'] is Map) return _view;
    for (final row in _sessions) {
      if (managementJson(row['record'])['id'] == _sessionId) return row;
    }
    return null;
  }

  String get _phase => _status['phase'] as String? ?? 'loading';
  bool get _configPending => _status['configChangePending'] == true;

  bool get _working =>
      const ['queued', 'running', 'cancelling'].contains(_phase);
  bool get _active => !['stopped', 'failed', 'loading'].contains(_phase);

  bool _isCurrent(String id, int epoch) =>
      mounted && !_disposed && _chosen.isCurrent(id, epoch);

  bool _recent(DateTime? value, int milliseconds) =>
      value != null &&
      DateTime.now().difference(value).inMilliseconds < milliseconds;
}
