import 'dart:async';
import 'dart:convert';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';
import 'package:uuid/uuid.dart';

String _adapterExitLabel(Object? outcome) => switch (outcome) {
  'graceful' => 'normal exit',
  'exitedWithError' => 'nonzero exit',
  'forced' => 'forced termination',
  'forcedHostDeadline' => 'Host shutdown deadline',
  _ => 'cleanup unconfirmed',
};

/// Small foreground-only dock monitor. Its read request carries no session
/// transcript or approval payload. Reconnection errors hide stale counts.
class ManagementAttentionButton extends StatefulWidget {
  const ManagementAttentionButton({
    super.key,
    required this.load,
    required this.onTap,
    this.active = true,
    this.open = false,
    this.compact = false,
    this.connectionIdentity,
  });
  final Future<ManagementJson> Function() load;
  final void Function(String? target) onTap;
  final bool active;
  final bool open;
  final bool compact;
  final Object? connectionIdentity;
  @override
  State<ManagementAttentionButton> createState() =>
      _ManagementAttentionButtonState();
}

class _ManagementAttentionButtonState extends State<ManagementAttentionButton>
    with WidgetsBindingObserver {
  final _attention = ManagementAttention();
  Timer? _timer;
  bool _busy = false;
  bool _foreground = true;
  int _epoch = 0;
  bool get _enabled => widget.active && _foreground;
  @override
  void initState() {
    super.initState();
    final lifecycle = WidgetsBinding.instance.lifecycleState;
    _foreground = lifecycle == null || lifecycle == AppLifecycleState.resumed;
    WidgetsBinding.instance.addObserver(this);
    WidgetsBinding.instance.addPostFrameCallback((_) => unawaited(_refresh()));
  }

  @override
  void didUpdateWidget(covariant ManagementAttentionButton old) {
    super.didUpdateWidget(old);
    if (old.active != widget.active ||
        !identical(old.connectionIdentity, widget.connectionIdentity)) {
      _epoch++;
      _timer?.cancel();
      _attention.invalidate(
        forget: !identical(old.connectionIdentity, widget.connectionIdentity),
      );
      if (_enabled) unawaited(_refresh());
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (!mounted) return;
    setState(() {
      _foreground = state == AppLifecycleState.resumed;
      _epoch++;
      _attention.invalidate();
    });
    _timer?.cancel();
    if (_enabled) unawaited(_refresh());
  }

  Future<void> _refresh() async {
    if (!mounted || !_enabled || _busy) return;
    _timer?.cancel();
    _busy = true;
    final epoch = _epoch;
    try {
      final value = await widget.load();
      if (!mounted || epoch != _epoch || !_enabled) return;
      setState(() => _attention.update(value));
    } catch (_) {
      if (mounted && epoch == _epoch)
        setState(() => _attention.invalidate(forget: true));
    } finally {
      _busy = false;
      if (mounted && _enabled) {
        _timer = Timer(
          Duration(seconds: epoch == _epoch ? 3 : 0),
          () => unawaited(_refresh()),
        );
      }
    }
  }

  @override
  void dispose() {
    _epoch++;
    _timer?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final count = _attention.pendingCount + _attention.unreadCount;
    final icon = Badge(
      isLabelVisible: count > 0,
      label: Text(count > 99 ? '99+' : '$count'),
      child: Icon(
        widget.open ? Icons.smart_toy : Icons.smart_toy_outlined,
        size: widget.compact ? 16 : 24,
      ),
    );
    void tap() {
      final target = widget.open ? null : _attention.target;
      if (target != null) setState(() => _attention.acknowledge(target));
      widget.onTap(target);
    }

    return widget.compact
        ? Tooltip(
            message: _attention.tooltip,
            child: InkWell(
              onTap: tap,
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8),
                child: icon,
              ),
            ),
          )
        : IconButton(tooltip: _attention.tooltip, onPressed: tap, icon: icon);
  }
}

/// On-demand archive pages are kept separate from the frequently refreshed
/// recent receipts. Unmounting on scope or policy change discards every page.
class _ManagementReceiptArchive extends StatefulWidget {
  const _ManagementReceiptArchive({
    super.key,
    required this.client,
    required this.sessionId,
  });
  final ManagementAgentClient client;
  final String sessionId;
  @override
  State<_ManagementReceiptArchive> createState() =>
      _ManagementReceiptArchiveState();
}

class _ManagementReceiptArchiveState extends State<_ManagementReceiptArchive> {
  final _query = TextEditingController();
  ManagementJson? _page;
  final List<String?> _back = [];
  String? _before;
  bool _busy = false;
  bool _searching = false;
  String? _error;
  static final _uuid = RegExp(
    r'^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$',
  );
  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  Future<void> _load({
    String? before,
    String? action,
    bool reset = false,
    bool goBack = false,
  }) async {
    if (_busy) return;
    if (action != null && !_uuid.hasMatch(action)) {
      setState(() => _error = 'Enter a complete Action ID.');
      return;
    }
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final page = await widget.client.actionReceipts(
        widget.sessionId,
        beforeActionId: before,
        actionId: action,
      );
      if (!mounted) return;
      final items = managementItems(page['items']);
      if (page['managementSessionId'] != widget.sessionId ||
          items.length > 16 ||
          items.any(
            (r) =>
                r['actionId'] is! String ||
                !_uuid.hasMatch(r['actionId'] as String),
          ) ||
          items.map((r) => r['actionId']).toSet().length != items.length ||
          (action != null &&
              (items.length > 1 ||
                  items.any((r) => r['actionId'] != action))) ||
          (page['hasOlder'] == true &&
              (items.isEmpty ||
                  page['nextBeforeActionId'] != items.last['actionId'] ||
                  page['nextBeforeActionId'] == before))) {
        throw const FormatException('Invalid receipt archive');
      }
      setState(() {
        if (reset || action != null || page['cursorExpired'] == true) {
          _back.clear();
        } else if (goBack) {
          if (_back.isNotEmpty) _back.removeLast();
        } else if (before != null) {
          _back.add(_before);
        }
        _before = before;
        _searching = action != null;
        _page = page;
      });
    } catch (_) {
      if (mounted)
        setState(
          () => _error =
              'Could not read saved receipts. Refresh history to retry.',
        );
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final items = managementItems(_page?['items']);
    final next = _page?['nextBeforeActionId'] as String?;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_page == null)
          OutlinedButton(
            onPressed: _busy ? null : () => unawaited(_load(reset: true)),
            child: const Text('Browse receipt history'),
          )
        else ...[
          TextField(
            controller: _query,
            decoration: InputDecoration(
              labelText: 'Action ID',
              suffixIcon: IconButton(
                tooltip: 'Find exact receipt',
                icon: const Icon(Icons.search),
                onPressed: _busy
                    ? null
                    : () => unawaited(
                        _load(action: _query.text.trim(), reset: true),
                      ),
              ),
            ),
            onSubmitted: (text) =>
                unawaited(_load(action: text.trim(), reset: true)),
          ),
          Wrap(
            spacing: 4,
            children: [
              TextButton(
                onPressed: _busy ? null : () => unawaited(_load(reset: true)),
                child: const Text('Newest'),
              ),
              TextButton(
                onPressed: _busy || _searching || _back.isEmpty
                    ? null
                    : () => unawaited(_load(before: _back.last, goBack: true)),
                child: const Text('Newer'),
              ),
              TextButton(
                onPressed:
                    _busy ||
                        _searching ||
                        _page?['hasOlder'] != true ||
                        next == null
                    ? null
                    : () => unawaited(_load(before: next)),
                child: const Text('Older'),
              ),
            ],
          ),
          if (_page?['cursorExpired'] == true)
            const Text('Older records were pruned. Select Newest to reload.')
          else if (items.isEmpty)
            const Text('No saved receipt found in this session.'),
          for (final receipt in items)
            ListTile(
              dense: true,
              title: Text("${receipt['actionKind']} · ${receipt['status']}"),
              subtitle: SelectableText(
                [
                  receipt['actionId'],
                  receipt['createdAt'],
                  receipt['note'],
                  if (receipt['taskStatus'] is String)
                    'Native turn: ${receipt['taskStatus']} (success not verified)',
                ].whereType<String>().join('\n'),
              ),
            ),
        ],
        if (_busy) const LinearProgressIndicator(),
        if (_error != null) Text(_error!),
      ],
    );
  }
}

class ManagementAgentPanel extends StatefulWidget {
  const ManagementAgentPanel({
    super.key,
    required this.client,
    required this.memory,
    required this.onClose,
    this.expanded = false,
    this.onToggleSize,
    this.mobileAccess,
    this.connected = true,
    this.active = true,
  });
  final ManagementAgentClient client;
  final ManagementSessionMemory memory;
  final VoidCallback onClose;
  final bool expanded;
  final VoidCallback? onToggleSize;

  /// Null for the authenticated desktop surface. Remote policy never exposes adapter paths.
  final ManagementJson? mobileAccess;
  final bool connected;
  final bool active;
  @override
  State<ManagementAgentPanel> createState() => _ManagementAgentPanelState();
}

class _ManagementAgentPanelState extends State<ManagementAgentPanel> {
  bool get _mobile => widget.mobileAccess != null;
  bool get _canControl =>
      widget.connected &&
      widget.active &&
      (!_mobile || widget.mobileAccess!['canControl'] == true);
  bool get _canReview =>
      _canControl && (!_mobile || widget.mobileAccess!['canReview'] == true);
  bool get _canRead =>
      widget.connected &&
      widget.active &&
      (!_mobile || widget.mobileAccess!['enabled'] == true);
  final _scroll = ScrollController();
  final _draft = TextEditingController();
  final _adapter = TextEditingController();
  final _search = TextEditingController();
  List<ManagementJson> _sessions = [];
  ManagementJson _status = {};
  ManagementJson _view = {};
  ManagementJson? _preferences;
  List<ManagementJson> _providers = [];
  String? _sessionId;
  String? _prefProvider;
  bool _mcpEnabled = true;
  String _mobileAccess = 'disabled';
  bool _historySearchEnabled = false;
  bool _settings = false;
  bool _busy = false;
  bool _refreshing = false;
  bool _refreshAgain = false;
  bool _loadingOlder = false;
  bool _fresh = false;
  bool _disposed = false;
  bool _listLoaded = false;
  bool _listDirty = true;
  bool _forceFollow = false;
  bool _restoreOffset = false;
  bool _historyCaughtUp = false;
  int _selectionEpoch = 0;
  DateTime? _lastList;
  DateTime? _lastHistory;
  int? _lastSavedCursor;
  String? _error;
  Timer? _timer;
  Timer? _probeTimer;
  bool _probePolling = false;
  int _probePolls = 0;
  int _probeEpoch = 0;

  ManagementSessionMemory get _memory => widget.memory;
  ManagementSessionCache? get _cache =>
      _sessionId == null ? null : _memory.cache(_sessionId!);
  String? get _generation => _status['generation'] as String?;
  String? get _turn => _status['turnId'] as String?;
  ManagementScope? get _scope => _sessionId == null || _generation == null
      ? null
      : ManagementScope(_sessionId!, _generation!);
  ManagementJson? get _record {
    if (_view['record'] is Map) return managementJson(_view['record']);
    for (final row in _sessions) {
      final record = managementJson(row['record']);
      if (record['id'] == _sessionId) return record;
    }
    return null;
  }

  String get _phase => _status['phase'] as String? ?? 'loading';
  bool get _active => !['stopped', 'failed', 'loading'].contains(_phase);
  bool _isCurrent(String id, int epoch) =>
      mounted && !_disposed && _sessionId == id && _selectionEpoch == epoch;
  bool _recent(DateTime? value, int milliseconds) =>
      value != null &&
      DateTime.now().difference(value).inMilliseconds < milliseconds;

  @override
  void initState() {
    super.initState();
    _sessions = List.of(_memory.sessionSummaries);
    _sessionId = _memory.selectedId;
    if (_sessionId != null) {
      _draft.text = _memory.draft(_sessionId!);
      _restoreOffset = true;
    }
    _draft.addListener(_rememberDraft);
    unawaited(_refresh());
  }

  void _rememberDraft() {
    final id = _sessionId;
    if (id != null) _memory.saveDraft(id, _draft.text);
  }

  @override
  void didUpdateWidget(covariant ManagementAgentPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!_canRead ||
        oldWidget.mobileAccess?['mode'] != widget.mobileAccess?['mode'] ||
        oldWidget.connected != widget.connected ||
        oldWidget.active != widget.active) {
      _fresh = false;
      _selectionEpoch++;
      _status = {};
      _view = {};
      _listDirty = true;
      _lastHistory = null;
      _historyCaughtUp = false;
      _timer?.cancel();
      _probeTimer?.cancel();
      _probeEpoch++;
      if (_canControl && _settings) _scheduleProbePoll();
      if (_canRead) unawaited(_refresh());
    }
    if (oldWidget.expanded != widget.expanded) {
      _rememberScroll();
      _restoreOffset = true;
      _restoreScroll();
    }
  }

  void _syncDraft(String id) {
    final draft = _memory.draft(id);
    if (_draft.text != draft) {
      _draft.value = TextEditingValue(
        text: draft,
        selection: TextSelection.collapsed(offset: draft.length),
      );
    }
  }

  void _rememberScroll() {
    final id = _sessionId;
    if (id != null && _scroll.hasClients)
      _memory.saveScroll(id, _scroll.offset);
  }

  @override
  void dispose() {
    _disposed = true;
    _rememberScroll();
    _timer?.cancel();
    _probeEpoch++;
    _probeTimer?.cancel();
    _draft.removeListener(_rememberDraft);
    _draft.dispose();
    _scroll.dispose();
    _adapter.dispose();
    _search.dispose();
    super.dispose();
  }

  void _select(String? id, {bool refresh = true}) {
    if (_sessionId == id) return;
    _rememberScroll();
    setState(() {
      _sessionId = id;
      _memory.selectedId = id;
      _selectionEpoch++;
      _status = {};
      _view = {};
      _fresh = false;
      _error = null;
      _lastHistory = null;
      _lastSavedCursor = null;
      _historyCaughtUp = false;
      _restoreOffset = true;
      _forceFollow = false;
      final draft = id == null ? '' : _memory.draft(id);
      _draft.value = TextEditingValue(
        text: draft,
        selection: TextSelection.collapsed(offset: draft.length),
      );
    });
    _restoreScroll();
    if (refresh) unawaited(_refresh());
  }

  void _restoreScroll() {
    final id = _sessionId;
    if (id == null) return;
    final epoch = _selectionEpoch;
    final offset = _memory.scroll(id);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!_isCurrent(id, epoch) || !_scroll.hasClients || !_restoreOffset)
        return;
      // If the cache has not loaded yet, retain the requested scroll
      // position until the initial durable page arrives.
      if (!_memory.cache(id).historyLoaded &&
          _memory.cache(id).messages.isEmpty)
        return;
      final pos = _scroll.position;
      _scroll.jumpTo(
        (offset ?? pos.maxScrollExtent)
            .clamp(pos.minScrollExtent, pos.maxScrollExtent)
            .toDouble(),
      );
      _restoreOffset = false;
    });
  }

  void _scrollToLatest(String id, int epoch) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_isCurrent(id, epoch) && _scroll.hasClients && !_restoreOffset) {
        _scroll.jumpTo(_scroll.position.maxScrollExtent);
      }
    });
  }

  Future<void> _loadPreferences() async {
    if (_mobile) {
      final access = widget.mobileAccess!;
      if (!_canControl) return;
      final providers = (access['providers'] as List? ?? const [])
          .whereType<String>()
          .map((p) => <String, Object?>{'provider': p})
          .toList();
      setState(() {
        _preferences = {
          'preferences': {
            'defaultProvider': access['defaultProvider'],
            'mcpEnabled': access['mcpEnabled'],
            'adapterPaths': <String, Object?>{},
          },
        };
        _providers = providers;
        _prefProvider = access['defaultProvider'] as String?;
        _mcpEnabled = access['mcpEnabled'] == true;
      });
      return;
    }
    final prefs = await widget.client.preferences();
    final snapshot = await widget.client.providerSnapshot();
    final providers = managementItems(snapshot['items']);
    if (!mounted || !_canControl) return;
    if (snapshot['preferencesRevision'] != null &&
        snapshot['preferencesRevision'] != prefs['revision']) {
      throw StateError('Adapter settings changed during discovery.');
    }
    final values = managementJson(prefs['preferences']);
    setState(() {
      _preferences = prefs;
      _providers = providers;
      _prefProvider = values['defaultProvider'] as String?;
      _mcpEnabled = values['mcpEnabled'] == true;
      _mobileAccess = values['mobileAccess'] as String? ?? 'disabled';
      _historySearchEnabled = values['historySearchEnabled'] == true;
      _loadAdapter();
    });
    _probeEpoch++;
    _probePolls = 0;
    _scheduleProbePoll();
  }

  bool get _hasCheckingProbe => _providers.any(
    (p) =>
        p['probe'] is Map && managementJson(p['probe'])['status'] == 'checking',
  );

  void _scheduleProbePoll() {
    _probeTimer?.cancel();
    if (!mounted ||
        !_settings ||
        _mobile ||
        !_canControl ||
        !_hasCheckingProbe ||
        _probePolls >= 30)
      return;
    _probeTimer = Timer(
      const Duration(seconds: 2),
      () => unawaited(_pollProbe()),
    );
  }

  Future<void> _updateProviderSnapshot() async {
    final epoch = _probeEpoch;
    final revision = _preferences?['revision'];
    final result = await widget.client.providerSnapshot();
    if (!mounted ||
        !_settings ||
        !_canControl ||
        epoch != _probeEpoch ||
        _preferences?['revision'] != revision)
      return;
    if (result['preferencesRevision'] != null &&
        result['preferencesRevision'] != revision) {
      setState(() {
        _providers = [
          for (final p in _providers)
            {
              ...p,
              'probe': {'status': 'notTested', 'handshakeVerified': false},
              'handshakeVerified': false,
            },
        ];
        _preferences = null;
        _error =
            'Saved adapter settings changed. Refresh adapters before testing.';
      });
      return;
    }
    setState(() => _providers = managementItems(result['items']));
  }

  Future<void> _pollProbe() async {
    if (!mounted || !_settings || _mobile || !_canControl || !_hasCheckingProbe)
      return;
    if (_busy || _refreshing || _loadingOlder || _probePolling) {
      _scheduleProbePoll();
      return;
    }
    _probePolling = true;
    _probePolls++;
    try {
      await _updateProviderSnapshot();
    } catch (_) {
      /* Manual refresh remains available after a bounded retry. */
    } finally {
      _probePolling = false;
      _scheduleProbePoll();
    }
  }

  void _loadAdapter() {
    final paths = managementJson(
      managementJson(_preferences!['preferences'])['adapterPaths'],
    );
    _adapter.text = paths[_prefProvider]?.toString() ?? '';
  }

  Future<void> _save() async {
    if (_mobile || !_canControl) return;
    final saved = _preferences;
    if (saved == null) return;
    final values = managementJson(saved['preferences']);
    final paths = managementJson(values['adapterPaths']);
    if (_prefProvider != null) {
      final path = _adapter.text.trim();
      if (path.isEmpty) {
        paths.remove(_prefProvider);
      } else {
        paths[_prefProvider!] = path;
      }
    }
    await widget.client.savePreferences(saved['revision'] as int, {
      'defaultProvider': _prefProvider,
      'mcpEnabled': _mcpEnabled,
      'adapterPaths': paths,
      'mobileAccess': _mobileAccess,
      'historySearchEnabled': _historySearchEnabled,
    });
    await _loadPreferences();
    if (mounted) setState(() => _settings = false);
  }

  void _schedule({bool immediate = false}) {
    _timer?.cancel();
    if (_disposed || !_canRead) return;
    final delay = immediate
        ? 0
        : _active
        ? (_mobile ? 650 : 450)
        : 1800;
    _timer = Timer(Duration(milliseconds: delay), () => unawaited(_refresh()));
  }

  Future<void> _refresh() async {
    if (_disposed || !_canRead) return;
    final requestEpoch = _selectionEpoch;
    if (_refreshing || _loadingOlder || _busy) {
      _refreshAgain = true;
      return;
    }
    _refreshing = true;
    _refreshAgain = false;
    _timer?.cancel();
    try {
      if (_listDirty || !_recent(_lastList, 2200)) {
        final archived = _memory.includeArchived;
        final sessions = await widget.client.sessions(
          includeArchived: archived,
        );
        if (!mounted || !_canRead || requestEpoch != _selectionEpoch) return;
        if (_busy || archived != _memory.includeArchived) {
          _refreshAgain = true;
          return;
        }
        final ids = <String>{};
        for (final item in sessions) {
          final id = managementJson(item['record'])['id'];
          if (id is! String || !ids.add(id))
            throw const FormatException('Invalid session list');
        }
        setState(() {
          _sessions = sessions;
          _memory.sessionSummaries = List.of(sessions);
          _listLoaded = true;
          _listDirty = false;
          _lastList = DateTime.now();
        });
        final pending = _memory.pendingCreate;
        if (pending != null && ids.contains(pending['id'])) {
          _memory.pendingCreate = null;
          _select(pending['id'] as String, refresh: false);
        } else if (_sessionId == null || !ids.contains(_sessionId)) {
          _select(
            sessions.isEmpty
                ? null
                : managementJson(sessions.first['record'])['id'] as String,
            refresh: false,
          );
        }
      }
      final id = _sessionId;
      if (id == null) return;
      final epoch = _selectionEpoch;
      final view = await widget.client.status(id);
      if (!_isCurrent(id, epoch) || _busy) {
        _refreshAgain = true;
        return;
      }
      _syncDraft(id);
      final record = managementJson(view['record']);
      if (record['id'] != id)
        throw const FormatException('Management session changed');
      final live = managementJson(view['live']);
      final gen = live['generation'] as String?;
      final savedThrough = live['historySavedThroughCursor'] as int?;
      final cache = _memory.cache(id);
      final follow =
          _forceFollow ||
          (!_restoreOffset &&
              (!_scroll.hasClients || _scroll.position.extentAfter < 80));
      final beforeVersion = cache.version;
      setState(() {
        _status = live;
        _view = view;
        _fresh = true;
        if (_error?.startsWith('Could not refresh Management Agent') == true)
          _error = null;
      });
      if (!cache.historyLoaded) {
        final page = await widget.client.history(id);
        if (!_isCurrent(id, epoch)) return;
        cache.appendTail(page);
        _historyCaughtUp = true;
      } else if (!_historyCaughtUp ||
          cache.generation != gen ||
          _lastSavedCursor != savedThrough ||
          !_recent(_lastHistory, 3000)) {
        _historyCaughtUp = false;
        for (var i = 0; i < 4; i++) {
          final after = cache.afterSequence;
          final page = await widget.client.history(id, after: after);
          if (!_isCurrent(id, epoch)) return;
          cache.appendForward(page, after: after);
          if (page['hasMore'] != true) {
            _historyCaughtUp = true;
            break;
          }
        }
      }
      if (_historyCaughtUp) {
        _lastHistory = DateTime.now();
        _lastSavedCursor = savedThrough;
        cache.selectGeneration(gen);
        if (gen != null) {
          final scope = ManagementScope(id, gen);
          final latest = live['latestCursor'] as int? ?? 0;
          // Poll only missing live events; native replay and saved/live
          // duplicates are removed by the per-session cache.
          for (var i = 0; i < 4 && cache.liveCursor < latest; i++) {
            final after = cache.liveCursor;
            final page = await widget.client.events(scope, after);
            if (!_isCurrent(id, epoch)) return;
            cache.appendLive(page, after: after);
            if (page['hasMore'] != true) break;
          }
          if (cache.liveCursor < latest) _refreshAgain = true;
        }
      } else {
        _refreshAgain = true;
      }
      if (!_isCurrent(id, epoch)) return;
      if (cache.version != beforeVersion || _restoreOffset) {
        setState(() {});
        if (_restoreOffset) {
          _restoreScroll();
        } else if (follow) {
          _scrollToLatest(id, epoch);
        }
      }
      _forceFollow = false;
    } catch (_) {
      if (mounted)
        setState(() {
          _fresh = false;
          _error = 'Could not refresh Management Agent. Cached history is read-only until reconnected.';
        });
    } finally {
      _refreshing = false;
      if (!_disposed && !_busy && !_loadingOlder)
        _schedule(immediate: _refreshAgain);
    }
  }

  Future<void> _run(Future<void> Function() action) async {
    if (_busy || !_canControl) return;
    _timer?.cancel();
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await action();
    } catch (_) {
      if (mounted)
        setState(() {
          _fresh = false;
          _error = 'Request failed or its outcome is unknown. Inspect current state before retrying.';
        });
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        _listDirty = true;
        await _refresh();
      }
    }
  }

  Future<void> _loadOlder() async {
    final id = _sessionId;
    final cache = _cache;
    if (id == null ||
        cache == null ||
        !_canRead ||
        !cache.hasOlder ||
        _loadingOlder ||
        _refreshing ||
        _busy)
      return;
    final epoch = _selectionEpoch;
    final before = cache.beforeSequence!;
    final offset = _scroll.hasClients ? _scroll.offset : 0.0;
    final extent = _scroll.hasClients ? _scroll.position.maxScrollExtent : 0.0;
    _timer?.cancel();
    setState(() => _loadingOlder = true);
    try {
      final page = await widget.client.history(id, before: before);
      if (!_isCurrent(id, epoch)) return;
      cache.appendTail(page, before: before);
      setState(() {});
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (_isCurrent(id, epoch) && _scroll.hasClients) {
          final pos = _scroll.position;
          _scroll.jumpTo(
            (offset + pos.maxScrollExtent - extent)
                .clamp(pos.minScrollExtent, pos.maxScrollExtent)
                .toDouble(),
          );
        }
      });
    } catch (_) {
      if (_isCurrent(id, epoch))
        setState(() => _error = 'Earlier history could not be loaded.');
    } finally {
      if (mounted) {
        setState(() => _loadingOlder = false);
        _schedule(immediate: _refreshAgain);
      }
    }
  }

  Future<void> _create() async {
    // If creation timed out, retain its exact UUID. A retry must not create
    // another independent native session.
    if (!_canControl) return;
    if (_memory.pendingCreate == null) {
      if (_mobile || _preferences == null || _providers.isEmpty)
        await _loadPreferences();
      if (!mounted) return;
      final proposal = await showDialog<ManagementJson>(
        context: context,
        builder: (context) => _CreateManagementSessionDialog(
          providers: _providers,
          defaultProvider: _prefProvider,
          mcpEnabled: _mcpEnabled,
          mcpAllowed: !_mobile || widget.mobileAccess!['mcpEnabled'] == true,
        ),
      );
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
    _select(id, refresh: false);
  }

  Future<void> _editSession(ManagementJson record, String operation) async {
    if (!_canControl) return;
    final id = record['id'] as String;
    var title = record['title'] as String;
    var pinned = record['pinned'] == true;
    var archived = record['archived'] == true;
    switch (operation) {
      case 'rename':
        final result = await showDialog<String>(
          context: context,
          builder: (context) => _RenameManagementSessionDialog(title: title),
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

  Future<void> _send(ManagementScope scope) async {
    if (!_canControl ||
        !_fresh ||
        _sessionId != scope.sessionId ||
        _generation != scope.generation)
      return;
    final text = _draft.text;
    if (text.trim().isEmpty) return;
    if (utf8.encode(text).length > 65536) {
      if (mounted) setState(() => _error = 'Prompt exceeds the 64 KiB limit.');
      return;
    }
    final pending = _memory.beginPrompt(scope, text);
    if (pending == null) return;
    try {
      final reply = await widget.client.prompt(scope, text);
      if (reply['accepted'] != true)
        throw const FormatException('Prompt admission was not confirmed');
      _memory.finishPrompt(pending, accepted: true);
      if (mounted && _sessionId == scope.sessionId) {
        _syncDraft(scope.sessionId);
        _forceFollow = true;
      }
    } catch (_) {
      _memory.finishPrompt(pending, accepted: false);
      rethrow;
    }
  }

  String _providerName(Object? id) => switch (id) {
    'claude' => 'Claude Code',
    'codex' => 'Codex',
    'agy' => 'Antigravity',
    'devin' => 'Devin',
    'grok' => 'Grok',
    _ => 'Choose Agent',
  };

  Widget _configuration() {
    final provider = _providers
        .where((p) => p['provider'] == _prefProvider)
        .firstOrNull;
    final probe = provider?['probe'] is Map
        ? managementJson(provider!['probe'])
        : <String, Object?>{};
    final savedPaths = _preferences == null
        ? <String, Object?>{}
        : managementJson(
            managementJson(_preferences!['preferences'])['adapterPaths'],
          );
    final savedPath = savedPaths[_prefProvider]?.toString() ?? '';
    final probeStatus = probe['status']?.toString() ?? 'notTested';
    final discovery = provider?['discovery'] is Map
        ? managementJson(provider!['discovery'])
        : <String, Object?>{};
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        DropdownButtonFormField<String>(
          key: ValueKey('management-provider-${_prefProvider ?? "none"}'),
          initialValue: _prefProvider,
          decoration: const InputDecoration(
            labelText: 'Default Agent',
            isDense: true,
          ),
          isExpanded: true,
          items: _providers
              .map(
                (p) => DropdownMenuItem(
                  value: p['provider'] as String,
                  child: Text(
                    '${_providerName(p['provider'])}${p['available'] == true ? "" : " (adapter not found)"}',
                  ),
                ),
              )
              .toList(),
          onChanged: _busy || _preferences == null
              ? null
              : (id) => setState(() {
                  _prefProvider = id;
                  _loadAdapter();
                }),
        ),
        const SizedBox(height: 8),
        TextField(
          controller: _adapter,
          enabled: !_busy && _prefProvider != null,
          onChanged: (_) => setState(() {}),
          decoration: const InputDecoration(
            labelText: 'ACP adapter path (optional)',
            hintText: 'Use installed PATH by default',
            isDense: true,
          ),
        ),
        if (provider?['available'] == false) ...[
          Text(switch (discovery['status']) {
            'cliOnly' => 'CLI found, but its separate ACP adapter is missing.',
            'configuredPathUnavailable' => 'The saved ACP adapter path is unavailable. Correct it or clear it to use PATH.',
            _ => 'ACP adapter not found. Install it separately or enter an existing adapter path.',
          }),
          if (discovery['adapterPackage'] is String)
            Text(
              "ACP package: ${discovery['adapterPackage']}. Install separately, then refresh or save its absolute adapter path.",
            ),
        ],
        if (provider != null && probe.isNotEmpty) ...[
          Text('ACP initialize: $probeStatus'),
          if (probe['shutdownOutcome'] is String)
            Text(
              "Adapter exit: ${_adapterExitLabel(probe['shutdownOutcome'])}",
            ),
          if (probe['handshakeVerified'] == true)
            Text(
              "Protocol ${probe['protocolVersion']} · Resume: ${probe['loadSession'] == true ? 'supported' : 'not advertised'}",
            ),
          if (probe['handshakeVerified'] == true)
            Text(
              "MCP HTTP: ${probe['mcpHttp'] == true ? 'supported' : 'not advertised'} · SSE: ${probe['mcpSse'] == true ? 'supported' : 'not advertised'}",
            ),
          if (probe['checkedAt'] is String)
            Text("Last checked: ${probe['checkedAt']}"),
          if (probe['remoteCode'] != null)
            Text("Adapter error code: ${probe['remoteCode']}"),
          const Text(
            'Tests the saved adapter only. Conversation creation, login and prompt are not verified.',
          ),
          Wrap(
            children: [
              OutlinedButton(
                onPressed:
                    _busy ||
                        _prefProvider == null ||
                        _preferences == null ||
                        _adapter.text.trim() != savedPath ||
                        probeStatus == 'checking' ||
                        provider['available'] != true
                    ? null
                    : () => unawaited(
                        _run(() async {
                          final id = _prefProvider!;
                          final result = await widget.client.probeProvider(
                            id,
                            _preferences!['revision'] as int,
                          );
                          if (!mounted) return;
                          setState(
                            () => _providers = [
                              for (final p in _providers)
                                if (p['provider'] == id)
                                  {
                                    ...p,
                                    'probe': result,
                                    'handshakeVerified': false,
                                  }
                                else
                                  p,
                            ],
                          );
                          _probePolls = 0;
                          _scheduleProbePoll();
                        }),
                      ),
                child: const Text('Test ACP connection'),
              ),
              TextButton(
                onPressed: _busy
                    ? null
                    : () => unawaited(
                        _run(() async {
                          await _updateProviderSnapshot();
                          _probePolls = 0;
                          _scheduleProbePoll();
                        }),
                      ),
                child: const Text('Refresh test result'),
              ),
            ],
          ),
          if (_adapter.text.trim() != savedPath)
            const Text('Save adapter path before testing.'),
        ],
        SwitchListTile(
          dense: true,
          contentPadding: EdgeInsets.zero,
          title: const Text('Enable management MCP'),
          subtitle: const Text('Applies to newly created sessions'),
          value: _mcpEnabled,
          onChanged: _busy
              ? null
              : (value) => setState(() => _mcpEnabled = value),
        ),
        DropdownButtonFormField<String>(
          key: ValueKey('management-mobile-access-$_mobileAccess'),
          initialValue: _mobileAccess,
          isExpanded: true,
          decoration: const InputDecoration(
            labelText: 'Paired mobile management access',
            isDense: true,
          ),
          items: const [
            DropdownMenuItem(value: 'disabled', child: Text('Disabled')),
            DropdownMenuItem(value: 'readOnly', child: Text('Read only')),
            DropdownMenuItem(
              value: 'control',
              child: Text('Conversation control'),
            ),
            DropdownMenuItem(
              value: 'review',
              child: Text('Control and approve actions'),
            ),
          ],
          onChanged: _busy || _preferences == null
              ? null
              : (value) => setState(() => _mobileAccess = value ?? 'disabled'),
        ),
        const Text(
          'Applies to authenticated paired or relay devices on this Host. '
          'Only the last level allows remote approval of reviewed actions and ACP permissions.',
        ),
        SwitchListTile(
          dense: true,
          contentPadding: EdgeInsets.zero,
          title: const Text('Allow Agent history search'),
          subtitle: const Text(
            'Index bounded previous user-message summaries locally and share matching titles and session identities with the configured management Agent.',
          ),
          value: _historySearchEnabled,
          onChanged: _busy || _preferences == null
              ? null
              : (value) => setState(() => _historySearchEnabled = value),
        ),
        Row(
          children: [
            TextButton(
              onPressed: _busy ? null : () => unawaited(_run(_loadPreferences)),
              child: const Text('Refresh adapters'),
            ),
            const Spacer(),
            FilledButton(
              onPressed: _busy || _preferences == null
                  ? null
                  : () => unawaited(_run(_save)),
              child: const Text('Save'),
            ),
          ],
        ),
      ],
    );
  }

  Widget _reviewCard(ManagementJson receipt, ManagementScope scope) {
    final action = managementJson(receipt['action']);
    final status = receipt['status']?.toString() ?? '';
    final pending = status == 'pendingApproval';
    final actionId = receipt['actionId'] as String;
    final turnId = receipt['turnId'] as String;
    final kind = action['kind'];
    final targetDetails = managementJson(action['target']);
    final completeMessage =
        kind != 'agentMessage' ||
        (action['text'] is String &&
            (action['text'] as String).isNotEmpty &&
            utf8.encode(action['text'] as String).length <= 4096 &&
            targetDetails['sessionId'] is String &&
            targetDetails['tabId'] is String &&
            targetDetails['sessionInstanceId'] is int &&
            targetDetails['conversationId'] is String &&
            targetDetails['stateStartedAt'] is String &&
            targetDetails['provider'] is String);
    final known =
        [
          'settings',
          'openTerminal',
          'resumeSession',
          'agentMessage',
        ].contains(kind) &&
        completeMessage;
    final children = <Widget>[
      Text(switch (kind) {
        'settings' => 'Review settings changes',
        'openTerminal' => 'Open Terminal',
        'resumeSession' => 'Resume Agent session',
        'agentMessage' => 'Review Agent instruction',
        _ => 'Management action',
      }, style: const TextStyle(fontWeight: FontWeight.w600)),
    ];
    if (kind == 'settings') {
      for (final change in managementItems(action['changes'])) {
        children.add(
          Padding(
            padding: const EdgeInsets.symmetric(vertical: 4),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  change['path'].toString(),
                  style: const TextStyle(fontWeight: FontWeight.w500),
                ),
                SelectableText(
                  '${change['expectedValue']}  →  ${change['value']}',
                ),
              ],
            ),
          ),
        );
      }
    } else if (known) {
      final target = kind == 'resumeSession' || kind == 'agentMessage'
          ? managementJson(action['target'])
          : action;
      final workspace = managementJson(target['workspace']);
      children.add(
        SelectableText('${workspace['name']} · ${workspace['path']}'),
      );
      if (kind == 'resumeSession') {
        children.add(
          SelectableText(
            '${target['provider']} / ${target['accountLabel'] ?? target['accountId']}\n${target['profileName']}\n${target['providerSessionId']}\nAccount ID: ${target['accountId']}',
          ),
        );
      }
    }
    if (known && kind == 'agentMessage') {
      children.addAll([
        SelectableText(
          '${targetDetails['provider']} · ${targetDetails['tabId']}\nSession: ${targetDetails['sessionId']}\nPTY instance: ${targetDetails['sessionInstanceId']}\nConversation: ${targetDetails['conversationId']}\nIdle since: ${targetDetails['stateStartedAt']}',
        ),
        const Text('Exact instruction (submit once):'),
        SelectableText(action['text'] as String),
        const Text(
          'A delivered receipt does not confirm Agent task completion.',
        ),
      ]);
    }
    if (!known)
      children.add(
        const Text('Unsupported action. Update the client before approving.'),
      );
    children.add(
      Text(
        pending
            ? 'Pending approval · expires in ${receipt['expiresInSeconds']}s'
            : status,
      ),
    );
    final result = receipt['result'];
    if (result is Map && result['message'] is String) {
      children.add(Text(result['message'] as String));
    }
    if (result is Map && result['note'] is String) {
      children.add(Text(result['note'] as String));
    }
    if (pending)
      children.add(
        Row(
          mainAxisAlignment: MainAxisAlignment.end,
          children: [
            TextButton(
              onPressed: _busy || !_fresh || !_canReview
                  ? null
                  : () => unawaited(
                      _run(() async {
                        await widget.client.decide(
                          scope,
                          turnId,
                          actionId,
                          false,
                        );
                      }),
                    ),
              child: const Text('Decline'),
            ),
            const SizedBox(width: 8),
            FilledButton(
              onPressed: _busy || !_fresh || !_canReview || !known
                  ? null
                  : () => unawaited(
                      _run(() async {
                        await widget.client.decide(
                          scope,
                          turnId,
                          actionId,
                          true,
                        );
                      }),
                    ),
              child: const Text('Approve'),
            ),
          ],
        ),
      );
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(10),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: children,
        ),
      ),
    );
  }

  Widget _permissionCard(
    ManagementJson permission,
    ManagementScope scope,
    String turn,
  ) {
    final params = managementJson(permission['params']);
    final key = permission['key'] as String;
    final review = permission['review'] is Map
        ? managementJson(permission['review'])
        : <String, Object?>{};
    final call = review['toolCall'];
    final selectable = review['selectableOptionIds'] is List
        ? (review['selectableOptionIds'] as List).whereType<String>().toSet()
        : <String>{};
    final details = call == null
        ? ''
        : const JsonEncoder.withIndent('  ').convert(call);
    final complete =
        review['reason'] == 'ready' &&
        call is Map &&
        details.isNotEmpty &&
        details.length <= 16384;
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(10),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const Text(
              'Agent permission request',
              style: TextStyle(fontWeight: FontWeight.w600),
            ),
            if (call is Map)
              SelectableText(call['title']?.toString() ?? 'Tool operation'),
            if (review['source'] == 'sameTurnToolUpdate')
              const Text('Details matched to this turn’s tool call.'),
            if (!complete)
              const Text(
                'Incomplete or changed review. Cancel this permission.',
              ),
            const Text('Only one-time decisions are available.'),
            if (details.isNotEmpty)
              ExpansionTile(
                tilePadding: EdgeInsets.zero,
                initiallyExpanded: true,
                title: Text(
                  complete
                      ? 'Request details'
                      : 'Request details truncated; cancel this request',
                ),
                children: [
                  SelectableText(
                    details.length <= 16384
                        ? details
                        : details.substring(0, 16384),
                  ),
                ],
              ),
            Wrap(
              spacing: 6,
              runSpacing: 4,
              children: [
                for (final rawOption
                    in (params['options'] is List
                            ? params['options'] as List
                            : const [])
                        .whereType<Map>())
                  OutlinedButton(
                    onPressed:
                        _busy ||
                            !_fresh ||
                            !_canReview ||
                            !complete ||
                            !selectable.contains(rawOption['optionId']) ||
                            !const [
                              'allow_once',
                              'reject_once',
                            ].contains(rawOption['kind']) ||
                            permission['submitted'] == true
                        ? null
                        : () => unawaited(
                            _run(() async {
                              await widget.client.permission(
                                scope,
                                turn,
                                key,
                                rawOption['optionId'] as String,
                              );
                            }),
                          ),
                    child: Text('${rawOption['name']} (${rawOption['kind']})'),
                  ),
                TextButton(
                  onPressed:
                      _busy ||
                          !_fresh ||
                          !_canReview ||
                          permission['submitted'] == true
                      ? null
                      : () => unawaited(
                          _run(() async {
                            await widget.client.permission(
                              scope,
                              turn,
                              key,
                              null,
                            );
                          }),
                        ),
                  child: const Text('Cancel'),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }

  Widget _sessionSelector() {
    final record = _record;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
      child: Row(
        children: [
          Expanded(
            child: DropdownButton<String>(
              key: const Key('management-session-selector'),
              isExpanded: true,
              value:
                  _sessions.any(
                    (row) => managementJson(row['record'])['id'] == _sessionId,
                  )
                  ? _sessionId
                  : null,
              hint: const Text('Choose session'),
              items: [
                for (final row in _sessions)
                  DropdownMenuItem(
                    value: managementJson(row['record'])['id'] as String,
                    child: Text(
                      _sessionLabel(row),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
              ],
              onChanged: (id) => _select(id),
            ),
          ),
          if (_mobile)
            IconButton(
              tooltip: 'Search sessions',
              icon: const Icon(Icons.search, size: 18),
              onPressed: _sessions.isEmpty ? null : _openSessionSearch,
            ),
          IconButton(
            tooltip: _memory.pendingCreate == null
                ? 'New session'
                : 'Retry creating session',
            onPressed: _busy || !_canControl
                ? null
                : () => unawaited(_run(_create)),
            icon: const Icon(Icons.add, size: 18),
          ),
          _sessionMenu(record),
        ],
      ),
    );
  }

  Future<void> _openSessionSearch() async {
    final query = TextEditingController();
    try {
      final id = await showDialog<String>(
        context: context,
        builder: (context) => StatefulBuilder(
          builder: (context, setLocalState) {
            final rows = _sessions
                .where(
                  (row) =>
                      _sessionLabel(row)
                          .toLowerCase()
                          .contains(query.text.toLowerCase().trim()),
                )
                .toList();
            return AlertDialog(
              title: const Text('Search sessions'),
              content: SizedBox(
                width: 340,
                height: 380,
                child: Column(
                  children: [
                    TextField(
                      controller: query,
                      onChanged: (_) => setLocalState(() {}),
                      decoration: const InputDecoration(
                        hintText: 'Session name',
                      ),
                    ),
                    Expanded(
                      child: ListView.builder(
                        itemCount: rows.length,
                        itemBuilder: (context, index) {
                          final row = rows[index];
                          final id =
                              managementJson(row['record'])['id'] as String;
                          return ListTile(
                            title: Text(_sessionLabel(row)),
                            selected: id == _sessionId,
                            onTap: () => Navigator.pop(context, id),
                          );
                        },
                      ),
                    ),
                  ],
                ),
              ),
            );
          },
        ),
      );
      if (mounted &&
          id != null &&
          _sessions.any((row) => managementJson(row['record'])['id'] == id))
        _select(id);
    } finally {
      query.dispose();
    }
  }

  String _sessionLabel(ManagementJson row) {
    final record = managementJson(row['record']);
    final live = managementJson(row['live']);
    final pending = live['pendingApprovals'] as int? ?? 0;
    return "${record['pinned'] == true ? '★ ' : ''}${record['title']}${pending > 0 ? ' · $pending pending' : ''}";
  }

  Widget _sessionMenu(ManagementJson? record) {
    return PopupMenuButton<String>(
      tooltip: 'Session options',
      enabled: !_busy,
      icon: const Icon(Icons.more_vert, size: 18),
      itemBuilder: (context) => [
        if (record != null && _canControl && _fresh) ...[
          const PopupMenuItem(value: 'rename', child: Text('Rename')),
          PopupMenuItem(
            value: 'pin',
            child: Text(record['pinned'] == true ? 'Unpin' : 'Pin'),
          ),
          PopupMenuItem(
            value: 'archive',
            enabled: _fresh && !_active,
            child: Text(
              record['archived'] == true
                  ? 'Restore archived session'
                  : 'Archive',
            ),
          ),
        ],
        CheckedPopupMenuItem(
          value: 'showArchived',
          checked: _memory.includeArchived,
          child: const Text('Show archived'),
        ),
        if (_memory.pendingCreate != null)
          const PopupMenuItem(
            value: 'discardCreate',
            child: Text('Discard pending creation'),
          ),
      ],
      onSelected: (operation) {
        if (operation == 'showArchived') {
          setState(() => _memory.includeArchived = !_memory.includeArchived);
          _listDirty = true;
          unawaited(_refresh());
        } else if (operation == 'discardCreate') {
          setState(() => _memory.pendingCreate = null);
          _listDirty = true;
          unawaited(_refresh());
        } else if (record != null && _canControl && _fresh) {
          unawaited(_run(() => _editSession(record, operation)));
        }
      },
    );
  }

  Widget _sidebar() {
    final query = _search.text.toLowerCase().trim();
    final rows = _sessions.where((row) {
      final record = managementJson(row['record']);
      return "${record['title']} ${_providerName(record['provider'])}"
          .toLowerCase()
          .contains(query);
    }).toList();
    return SizedBox(
      width: 222,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.only(left: 10, right: 4),
            child: Row(
              children: [
                const Expanded(
                  child: Text(
                    'Sessions',
                    style: TextStyle(fontWeight: FontWeight.w600),
                  ),
                ),
                IconButton(
                  tooltip: 'New session',
                  onPressed: _busy || !_canControl
                      ? null
                      : () => unawaited(_run(_create)),
                  icon: const Icon(Icons.add, size: 18),
                ),
                _sessionMenu(_record),
              ],
            ),
          ),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 8),
            child: TextField(
              controller: _search,
              onChanged: (_) => setState(() {}),
              decoration: const InputDecoration(
                prefixIcon: Icon(Icons.search, size: 18),
                hintText: 'Search sessions',
                isDense: true,
              ),
            ),
          ),
          Expanded(
            child: ListView.builder(
              padding: const EdgeInsets.symmetric(vertical: 6),
              itemCount: rows.length,
              itemBuilder: (context, index) {
                final row = rows[index];
                final record = managementJson(row['record']);
                final live = managementJson(row['live']);
                final id = record['id'] as String;
                final pending = live['pendingApprovals'] as int? ?? 0;
                return ListTile(
                  dense: true,
                  selected: id == _sessionId,
                  key: ValueKey(id),
                  title: Text(
                    _sessionLabel(row),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                  subtitle: Text(
                    "${_providerName(record['provider'])} · ${live['phase']}${record['archived'] == true ? ' · archived' : ''}",
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                  trailing: pending > 0
                      ? Icon(
                          Icons.notification_important_outlined,
                          size: 16,
                          color: Theme.of(context).colorScheme.error,
                        )
                      : null,
                  onTap: () => _select(id),
                );
              },
            ),
          ),
        ],
      ),
    );
  }

  Widget _conversation() {
    final id = _sessionId;
    final record = _record;
    final scope = _scope;
    final cache = _cache;
    if (id == null || record == null || cache == null) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                _listLoaded
                    ? 'Create a management session to get started.'
                    : 'Loading management sessions…',
              ),
              const SizedBox(height: 10),
              FilledButton.icon(
                onPressed: _busy || !_listLoaded || !_canControl
                    ? null
                    : () => unawaited(_run(_create)),
                icon: const Icon(Icons.add),
                label: const Text('New session'),
              ),
            ],
          ),
        ),
      );
    }
    final pendingPrompt = _memory.pendingPrompt(id);
    final archived = record['archived'] == true;
    final attempted = record['launchAttempted'] == true;
    final native =
        record['nativeSessionId'] is String ||
        record['nativeSessionBound'] == true;
    final recoveryRequired = _view['recoveryRequired'] == true;
    final canResume = _view['canResume'] == true;
    final messages = cache.messages;
    final actions = _fresh && _canReview
        ? managementItems(_status['actions'])
        : <ManagementJson>[];
    final permissions = _fresh && _canReview
        ? managementItems(_status['permissions'])
        : <ManagementJson>[];
    final turn = _turn;
    final savedReceipts = _fresh
        ? managementItems(_view['recentActionReceipts'])
              .where(
                (saved) =>
                    saved['taskStatus'] is String ||
                    !actions.any(
                      (live) =>
                          live['actionId'] == saved['actionId'] &&
                          live['status'] == saved['status'],
                    ),
              )
              .toList()
        : <ManagementJson>[];
    final reviewWidgets = <Widget>[
      if (scope != null)
        for (final receipt in actions.reversed) _reviewCard(receipt, scope),
      if (scope != null && turn != null)
        for (final permission in permissions)
          _permissionCard(permission, scope, turn),
      if (savedReceipts.isNotEmpty)
        ExpansionTile(
          key: ValueKey('management-receipts-$id'),
          title: Text('Saved action receipts (${savedReceipts.length})'),
          children: [
            for (final receipt in savedReceipts)
              ListTile(
                dense: true,
                title: Text("${receipt['actionKind']} · ${receipt['status']}"),
                subtitle: SelectableText(
                  [
                    receipt['updatedAt'],
                    receipt['actionId'],
                    receipt['note'],
                    switch (receipt['taskStatus']) {
                      'startObserved' =>
                        'Matching native turn started; end not confirmed.',
                      'turnEnded' => 'Matching native turn ended; work success is not verified.',
                      'interrupted' => 'Matching native turn was interrupted.',
                      'notObserved' => 'Agent turn not verified.',
                      _ => null,
                    },
                    if (receipt['reportAvailable'] == true) 'A bounded Agent report is available to the management conversation.',
                  ].whereType<String>().join('\n'),
                ),
                trailing: receipt['verifyBeforeRetry'] == true
                    ? const Icon(Icons.warning_amber, size: 18)
                    : null,
              ),
          ],
        ),
      if (_fresh && _canRead && _view['receiptArchiveVersion'] == 1)
        _ManagementReceiptArchive(
          key: ValueKey('receipt-archive-$id-$_selectionEpoch'),
          client: widget.client,
          sessionId: id,
        ),
    ];
    final earlier = cache.hasOlder;
    final topCount = earlier ? 1 : 0;
    return Column(
      children: [
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 10),
          child: Row(
            children: [
              Expanded(
                child: Text(
                  "${_providerName(record['provider'])} · $_phase${archived ? ' · archived' : ''}",
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              if (_status['mcpConnected'] == true)
                const Tooltip(
                  message: 'MCP connected',
                  child: Icon(Icons.link, size: 16),
                ),
              if (_active)
                TextButton(
                  onPressed:
                      _busy ||
                          !_fresh ||
                          !_canControl ||
                          scope == null ||
                          _phase == 'stopping'
                      ? null
                      : () => unawaited(
                          _run(() async {
                            await widget.client.stop(scope);
                          }),
                        ),
                  child: Text(_phase == 'stopping' ? 'Stopping…' : 'Stop'),
                )
              else
                FilledButton(
                  onPressed:
                      _busy ||
                          !_fresh ||
                          !_canControl ||
                          archived ||
                          recoveryRequired ||
                          (attempted && !canResume)
                      ? null
                      : () => unawaited(
                          _run(() async {
                            await widget.client.start(id);
                          }),
                        ),
                  child: Text(native ? 'Resume' : 'Start'),
                ),
            ],
          ),
        ),
        if (recoveryRequired)
          const Padding(
            padding: EdgeInsets.all(8),
            child: Text(
              'The original conversation creation is uncertain. Create a separate session instead of silently starting another.',
            ),
          ),
        if (native &&
            attempted &&
            !canResume &&
            !_active &&
            !archived &&
            !recoveryRequired)
          const Padding(
            padding: EdgeInsets.all(8),
            child: Text(
              'This adapter cannot resume the original conversation. Saved history is read-only.',
            ),
          ),
        if (_mobile &&
            !_canReview &&
            (_status['pendingApprovals'] as int? ?? 0) > 0)
          const Padding(
            padding: EdgeInsets.all(6),
            child: Text('Pending review on the desktop.'),
          ),
        if (pendingPrompt != null)
          Row(
            children: [
              Expanded(
                child: Text(
                  pendingPrompt.uncertain
                      ? 'Previous prompt outcome is unknown. Inspect the conversation before retrying.'
                      : 'Prompt submission is awaiting acknowledgement.',
                ),
              ),
              if (pendingPrompt.uncertain)
                TextButton(
                  onPressed: _fresh && !_busy
                      ? () =>
                            setState(() => _memory.acknowledgeUnknownPrompt(id))
                      : null,
                  child: const Text('Dismiss warning'),
                ),
            ],
          ),
        if (_phase == 'stopping')
          const Padding(
            padding: EdgeInsets.all(8),
            child: Text(
              'Closing adapter and preserving the original conversation…',
            ),
          ),
        if (!_active &&
            _status['shutdownOutcome'] is String &&
            _status['shutdownOutcome'] != 'graceful')
          Padding(
            padding: const EdgeInsets.all(8),
            child: Text(
              "Adapter exit was not confirmed graceful: ${_adapterExitLabel(_status['shutdownOutcome'])}. Native history may be incomplete; Resume uses the original session only.",
            ),
          ),
        if (_phase == 'failed' && native && canResume)
          Padding(
            padding: const EdgeInsets.all(8),
            child: Text(
              _status['failureStage'] == 'sessionLoad'
                  ? 'Original session could not be loaded. Saved history is retained; Resume retries only that conversation.'
                  : 'The original session is retained. Resume retries only that conversation.',
            ),
          ),
        if (_status['error'] is String)
          Padding(
            padding: const EdgeInsets.all(8),
            child: Text(_status['error'] as String),
          ),
        if (_status['historyError'] == true)
          Row(
            children: [
              const Expanded(
                child: Text('Some live history has not been saved.'),
              ),
              TextButton(
                onPressed: _busy || _active || !_fresh || !_canControl
                    ? null
                    : () => unawaited(
                        _run(() async {
                          await widget.client.flushHistory(id);
                        }),
                      ),
                child: const Text('Retry save'),
              ),
            ],
          ),
        if (cache.historyGap || cache.historyPruned || cache.localLimit)
          Padding(
            padding: const EdgeInsets.all(6),
            child: Text(
              cache.localLimit
                  ? 'Local history window limit reached. Newest messages are retained.'
                  : 'Some earlier history is unavailable or has been pruned.',
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
        const Divider(height: 1),
        Expanded(
          child: NotificationListener<ScrollNotification>(
            onNotification: (notification) {
              if (notification is ScrollUpdateNotification &&
                  notification.metrics.pixels < 64 &&
                  (notification.scrollDelta ?? 0) < 0 &&
                  earlier &&
                  !_loadingOlder &&
                  !_refreshing &&
                  !_busy) {
                WidgetsBinding.instance.addPostFrameCallback((_) {
                  if (mounted && _sessionId == id) unawaited(_loadOlder());
                });
              }
              return false;
            },
            child: ListView.builder(
              key: ValueKey('management-history-$id'),
              controller: _scroll,
              padding: const EdgeInsets.all(10),
              itemCount:
                  topCount +
                  messages.length +
                  reviewWidgets.length +
                  (messages.isEmpty ? 1 : 0),
              itemBuilder: (context, index) {
                if (earlier && index == 0)
                  return TextButton(
                    onPressed: _loadingOlder || _busy
                        ? null
                        : () => unawaited(_loadOlder()),
                    child: Text(
                      _loadingOlder
                          ? 'Loading earlier messages…'
                          : 'Load earlier messages',
                    ),
                  );
                index -= topCount;
                if (index < messages.length) {
                  final message = messages[index];
                  return Padding(
                    padding: const EdgeInsets.only(bottom: 10),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          message.kind == 'user'
                              ? 'You'
                              : message.kind == 'assistant'
                              ? 'Agent'
                              : message.kind,
                          style: Theme.of(context).textTheme.labelSmall,
                        ),
                        SelectableText(message.text),
                      ],
                    ),
                  );
                }
                index -= messages.length;
                if (messages.isEmpty) {
                  if (index == 0)
                    return const Padding(
                      padding: EdgeInsets.all(8),
                      child: Text(
                        'Ask about projects, Agents, settings, or opening a Terminal.',
                      ),
                    );
                  index--;
                }
                return reviewWidgets[index];
              },
            ),
          ),
        ),
        const Divider(height: 1),
        Padding(
          padding: const EdgeInsets.all(10),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              Expanded(
                child: TextField(
                  key: ValueKey('management-agent-input-$id'),
                  controller: _draft,
                  minLines: 1,
                  maxLines: 5,
                  enabled:
                      !archived &&
                      (!_mobile || widget.mobileAccess!['canControl'] == true),
                  decoration: const InputDecoration(
                    hintText: 'Ask Management Agent…',
                    isDense: true,
                  ),
                ),
              ),
              if (_phase == 'running' || _phase == 'queued')
                IconButton(
                  tooltip: 'Cancel turn',
                  onPressed:
                      _busy ||
                          !_fresh ||
                          !_canControl ||
                          scope == null ||
                          turn == null
                      ? null
                      : () => unawaited(
                          _run(() async {
                            await widget.client.cancel(scope, turn);
                          }),
                        ),
                  icon: const Icon(Icons.stop_circle_outlined),
                )
              else
                IconButton(
                  tooltip: 'Send',
                  onPressed:
                      _busy ||
                          !_fresh ||
                          !_canControl ||
                          scope == null ||
                          _phase != 'ready' ||
                          pendingPrompt != null ||
                          archived
                      ? null
                      : () => unawaited(_run(() => _send(scope))),
                  icon: const Icon(Icons.send),
                ),
            ],
          ),
        ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    return Material(
      color: Theme.of(context).colorScheme.surface,
      elevation: 12,
      borderRadius: BorderRadius.circular(12),
      clipBehavior: Clip.antiAlias,
      child: Column(
        children: [
          Padding(
            padding: const EdgeInsets.only(left: 10, right: 2, top: 4),
            child: Row(
              children: [
                const Icon(Icons.smart_toy_outlined, size: 18),
                const SizedBox(width: 6),
                Expanded(
                  child: Text(
                    'Management Agent',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.titleMedium,
                  ),
                ),
                IconButton(
                  tooltip: 'Refresh',
                  onPressed: _busy
                      ? null
                      : () {
                          _listDirty = true;
                          _lastHistory = null;
                          unawaited(_refresh());
                        },
                  icon: const Icon(Icons.refresh, size: 18),
                ),
                if (!_mobile)
                  IconButton(
                    tooltip: 'Settings',
                    onPressed: _busy
                        ? null
                        : () {
                            _rememberScroll();
                            _restoreOffset = true;
                            setState(() => _settings = !_settings);
                            _probeEpoch++;
                            _probeTimer?.cancel();
                            if (_settings)
                              unawaited(_run(_loadPreferences));
                            else
                              _restoreScroll();
                          },
                    icon: const Icon(Icons.settings_outlined, size: 18),
                  ),
                if (widget.onToggleSize != null)
                  IconButton(
                    tooltip: widget.expanded ? 'Compact panel' : 'Expand panel',
                    onPressed: widget.onToggleSize,
                    icon: Icon(
                      widget.expanded
                          ? Icons.fullscreen_exit
                          : Icons.fullscreen,
                      size: 18,
                    ),
                  ),
                IconButton(
                  tooltip: 'Collapse',
                  onPressed: widget.onClose,
                  icon: const Icon(Icons.close, size: 18),
                ),
              ],
            ),
          ),
          if (_mobile && !_canRead)
            const Padding(
              padding: EdgeInsets.all(6),
              child: Text('Disconnected · cached history only'),
            ),
          if (_mobile && _canRead && !_canControl)
            const Padding(
              padding: EdgeInsets.all(6),
              child: Text('Read-only access'),
            ),
          if (_busy) const LinearProgressIndicator(minHeight: 2),
          if (_error != null)
            Padding(
              padding: const EdgeInsets.all(6),
              child: Text(
                _error!,
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            ),
          if (_memory.pendingCreate != null)
            const Padding(
              padding: EdgeInsets.all(6),
              child: Text(
                'Session creation is pending. Retry using the same session ID.',
              ),
            ),
          const Divider(height: 1),
          if (_settings)
            Expanded(
              child: SingleChildScrollView(
                padding: const EdgeInsets.all(12),
                child: _configuration(),
              ),
            )
          else
            Expanded(
              child: LayoutBuilder(
                builder: (context, constraints) {
                  if (widget.expanded && constraints.maxWidth >= 680) {
                    return Row(
                      children: [
                        _sidebar(),
                        const VerticalDivider(width: 1),
                        Expanded(child: _conversation()),
                      ],
                    );
                  }
                  return Column(
                    children: [
                      _sessionSelector(),
                      Expanded(child: _conversation()),
                    ],
                  );
                },
              ),
            ),
        ],
      ),
    );
  }
}

class _CreateManagementSessionDialog extends StatefulWidget {
  const _CreateManagementSessionDialog({
    required this.providers,
    required this.defaultProvider,
    required this.mcpEnabled,
    this.mcpAllowed = true,
  });
  final bool mcpAllowed;
  final List<ManagementJson> providers;
  final String? defaultProvider;
  final bool mcpEnabled;
  @override
  State<_CreateManagementSessionDialog> createState() =>
      _CreateManagementSessionDialogState();
}

class _CreateManagementSessionDialogState
    extends State<_CreateManagementSessionDialog> {
  final _title = TextEditingController(text: 'New session');
  String? _provider;
  late bool _mcp;
  @override
  void initState() {
    super.initState();
    _mcp = widget.mcpEnabled;
    _provider =
        widget.providers.any((p) => p['provider'] == widget.defaultProvider)
        ? widget.defaultProvider
        : null;
  }

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('New management session'),
      content: SizedBox(
        width: 340,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            TextField(
              controller: _title,
              maxLength: 80,
              onChanged: (_) => setState(() {}),
              decoration: const InputDecoration(labelText: 'Session title'),
            ),
            DropdownButtonFormField<String>(
              initialValue: _provider,
              isExpanded: true,
              decoration: const InputDecoration(labelText: 'Agent'),
              items: [
                for (final p in widget.providers)
                  DropdownMenuItem(
                    value: p['provider'] as String,
                    child: Text(
                      "${p['provider']}${p['available'] == false ? ' (adapter not found)' : ''}",
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
              ],
              onChanged: (id) => setState(() => _provider = id),
            ),
            SwitchListTile(
              contentPadding: EdgeInsets.zero,
              title: const Text('Management MCP'),
              value: _mcp,
              onChanged: widget.mcpAllowed
                  ? (v) => setState(() => _mcp = v)
                  : null,
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: _provider == null || _title.text.trim().isEmpty
              ? null
              : () => Navigator.pop(context, {
                  'provider': _provider,
                  'title': _title.text.trim(),
                  'mcpEnabled': _mcp,
                }),
          child: const Text('Create'),
        ),
      ],
    );
  }
}

class _RenameManagementSessionDialog extends StatefulWidget {
  const _RenameManagementSessionDialog({required this.title});
  final String title;
  @override
  State<_RenameManagementSessionDialog> createState() =>
      _RenameManagementSessionDialogState();
}

class _RenameManagementSessionDialogState
    extends State<_RenameManagementSessionDialog> {
  late final TextEditingController _title;
  @override
  void initState() {
    super.initState();
    _title = TextEditingController(text: widget.title);
  }

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const Text('Rename session'),
    content: TextField(
      controller: _title,
      maxLength: 80,
      autofocus: true,
      onChanged: (_) => setState(() {}),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: const Text('Cancel'),
      ),
      FilledButton(
        onPressed: _title.text.trim().isEmpty
            ? null
            : () => Navigator.pop(context, _title.text.trim()),
        child: const Text('Save'),
      ),
    ],
  );
}
