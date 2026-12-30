import 'dart:async';

import 'package:alera_management/alera_management.dart';

import 'management_chat_cadence.dart';

/// The validated session list after one synchronization.
final class ManagementSessionListSyncResult {
  const ManagementSessionListSyncResult({
    required this.sessions,
    required this.ids,
    required this.sameList,
  });

  final List<ManagementJson> sessions;
  final Set<String> ids;
  final bool sameList;
}

/// What changed while the selected conversation was synchronized.
final class ManagementConversationSyncResult {
  const ManagementConversationSyncResult({
    required this.cache,
    required this.beforeVersion,
    required this.changed,
    required this.arrived,
  });

  final ManagementSessionCache cache;
  final int beforeVersion;
  final bool changed;
  final bool arrived;
}

/// Owns polling and transcript synchronization for one management chat panel.
final class ManagementChatSyncController {
  ManagementChatSyncController({
    required ManagementAgentClient client,
    required this.memory,
    required bool Function() mobile,
    required bool Function() canRead,
    required Future<void> Function() refresh,
    this.hearsChanges = false,
    String? Function()? selected,
  }) : _client = client,
       _selected = selected,
       _mobile = mobile,
       _canRead = canRead,
       _refresh = refresh;

  ManagementAgentClient _client;
  ManagementSessionMemory memory;
  final bool Function() _mobile;
  final bool Function() _canRead;
  final Future<void> Function() _refresh;
  final String? Function()? _selected;

  /// Without a notice an idle chat was asked about this often, and still is
  /// with a Host that does not promise any.
  static const pollInterval = Duration(milliseconds: 1800);

  /// Finds what a lost notice left out.
  static const backupInterval = Duration(seconds: 15);

  /// Whether the app passes on what the Host says about changes.
  final bool hearsChanges;
  Timer? _timer;
  bool _waitsLong = false;
  int _listChanges = 0;
  bool _cadenceListening = false;
  int _pollAtTick = 0;
  bool _disposed = false;

  List<ManagementJson> sessions = [];
  ManagementJson status = {};
  ManagementJson view = {};
  bool refreshing = false;
  bool refreshAgain = false;
  bool loadingOlder = false;
  bool fresh = false;
  bool listLoaded = false;
  bool listDirty = true;
  bool historyCaughtUp = false;
  DateTime? lastList;
  DateTime? lastHistory;
  int? lastSavedCursor;
  String? error;
  String? syncWarning;
  String? preparedId;
  Future<String?>? preparing;

  ManagementAgentClient get client => _client;
  set client(ManagementAgentClient value) => _client = value;

  String get phase => status['phase'] as String? ?? 'loading';
  bool get working => const ['queued', 'running', 'cancelling'].contains(phase);
  bool get active => !['stopped', 'failed', 'loading'].contains(phase);

  /// Whether nothing is expected before the Host says so. Anything the app
  /// itself still waits for keeps the shorter interval.
  bool get _quiet {
    if (!hearsChanges || syncWarning != null || !listLoaded || listDirty) {
      return false;
    }
    final id = _selected?.call();
    if (id == null) {
      // Only the list is shown, for example beside the group chat.
      return sessions.any((row) => row['changesAnnounced'] == true);
    }
    return fresh &&
        view['changesAnnounced'] == true &&
        managementJson(view['record'])['id'] == id &&
        historyCaughtUp &&
        !_decisionsOpen &&
        memory.outgoing(id) == null &&
        (memory.queue(id).isEmpty || memory.queue(id).paused);
  }

  /// A proposal ends by itself after a while, which nobody tells.
  bool get _decisionsOpen =>
      (status['pendingApprovals'] as int? ?? 0) > 0 ||
      (status['actions'] as List? ?? const []).any(
        (action) => const [
          'pendingApproval',
          'applying',
          'queued',
        ].contains(managementJson(action)['status']),
      );

  /// Another conversation changed, or any may have. The list is read again
  /// with the next refresh, which comes no later than it always did.
  void noteListChange() {
    _listChanges++;
    listDirty = true;
    if (_waitsLong) schedule();
  }

  void schedule({bool immediate = false}) {
    cancelPolling();
    if (_disposed || !_canRead()) return;
    if (immediate) {
      _timer = Timer(Duration.zero, () => unawaited(_refresh()));
      return;
    }
    if (fresh && syncWarning == null && (working || phase == 'starting')) {
      final stepTicks = _mobile() ? 3 : 2;
      _pollAtTick =
          ((ManagementChatCadence.instance.tick ~/ stepTicks) + 1) * stepTicks;
      _cadenceListening = true;
      ManagementChatCadence.instance.addListener(_onCadenceTick);
      return;
    }
    _waitsLong = _quiet;
    _timer = Timer(
      _waitsLong ? backupInterval : pollInterval,
      () => unawaited(_refresh()),
    );
  }

  void _onCadenceTick() {
    if (_disposed || !_canRead()) {
      cancelPolling();
      return;
    }
    if (ManagementChatCadence.instance.tick < _pollAtTick) return;
    cancelPolling();
    unawaited(_refresh());
  }

  void cancelPolling() {
    _timer?.cancel();
    _timer = null;
    _waitsLong = false;
    if (_cadenceListening) {
      _cadenceListening = false;
      ManagementChatCadence.instance.removeListener(_onCadenceTick);
    }
  }

  void dispose() {
    _disposed = true;
    cancelPolling();
  }

  bool _recent(DateTime? value, int milliseconds) =>
      value != null &&
      DateTime.now().difference(value).inMilliseconds < milliseconds;

  void _resetTranscriptSync() {
    lastHistory = null;
    lastSavedCursor = null;
    historyCaughtUp = false;
  }

  /// Reads back to what was on screen when the app was closed.
  Future<void> reachPlace(String id, bool Function() isCurrent) async {
    if (!memory.places.isReady) await memory.places.ready;
    final cache = memory.cache(id);
    final place = memory.places.chat(id);
    if (place == null) return;
    for (var pages = 0; pages < 10 && cache.hasOlder; pages++) {
      if (!isCurrent() ||
          cache.messages.any((message) => message.key == place.message)) {
        return;
      }
      final before = cache.beforeSequence!;
      final page = await _client.history(id, before: before, limit: 128);
      if (!isCurrent()) return;
      cache.appendTail(page, before: before);
    }
  }

  /// A page ends anywhere, often inside an answer whose start is then missing.
  /// Reads on until the oldest row is a message that began a turn.
  Future<void> readWholeTurns(String id, bool Function() isCurrent) async {
    final cache = memory.cache(id);
    for (var pages = 0; pages < 4 && cache.hasOlder; pages++) {
      if (cache.messages.firstOrNull?.startsTurn == true) return;
      final before = cache.beforeSequence!;
      final page = await _client.history(id, before: before, limit: 128);
      if (!isCurrent()) return;
      cache.appendTail(page, before: before);
    }
  }

  /// Reads and validates the lightweight list of conversations.
  Future<ManagementSessionListSyncResult?> syncSessionList({
    required bool Function() isCurrent,
    required bool Function() busy,
  }) async {
    final archived = memory.includeArchived;
    final changes = _listChanges;
    final fetched = await _client.sessions(includeArchived: archived);
    if (!isCurrent()) return null;
    if (busy() || archived != memory.includeArchived) {
      refreshAgain = true;
      return null;
    }
    final ids = <String>{};
    for (final item in fetched) {
      final id = managementJson(item['record'])['id'];
      if (id is! String || !ids.add(id)) {
        throw const FormatException('Invalid session list');
      }
    }
    final sameList = listLoaded && managementSameAnswer(sessions, fetched);
    sessions = fetched;
    memory.sessionSummaries = List.of(fetched);
    listLoaded = true;
    // A change in the meantime may be missing in this answer.
    listDirty = changes != _listChanges;
    lastList = DateTime.now();
    return ManagementSessionListSyncResult(
      sessions: fetched,
      ids: ids,
      sameList: sameList,
    );
  }

  /// Loads one older page, then completes partial turns at its edge.
  Future<void> loadOlder({
    required String? id,
    required bool Function() isCurrent,
    required bool Function() busy,
    required void Function() notify,
    required void Function(List<ManagementMessage> messages)
    admitEarlierAnswers,
  }) async {
    if (id == null) return;
    final cache = memory.cache(id);
    if (!_canRead() ||
        !cache.hasOlder ||
        loadingOlder ||
        refreshing ||
        busy()) {
      return;
    }
    final before = cache.beforeSequence!;
    cancelPolling();
    loadingOlder = true;
    notify();
    try {
      final page = await _client.history(id, before: before);
      if (!isCurrent()) return;
      cache.appendTail(page, before: before);
      await readWholeTurns(id, isCurrent);
      if (!isCurrent()) return;
      admitEarlierAnswers(cache.messages);
      // Older rows grow before the center sliver. The viewport keeps its
      // offset without measuring or estimating the entire preceding page.
      notify();
    } catch (_) {
      if (isCurrent()) {
        error = 'Earlier history could not be loaded.';
        notify();
      }
    } finally {
      if (!_disposed) {
        loadingOlder = false;
        notify();
        schedule(immediate: refreshAgain);
      }
    }
  }

  bool settleOutgoing(String id, List<ManagementMessage> messages) {
    final outgoing = memory.outgoing(id);
    if (outgoing == null) return false;
    final accepted = outgoing.acceptedAt;
    // An accepted message whose event was dropped must not wait forever.
    if (!outgoing.arrivedIn(messages) &&
        (accepted == null || _recent(accepted, 5000))) {
      return false;
    }
    memory.setOutgoing(id, null);
    return true;
  }

  /// Reads the selected status, saved history and missing live events.
  Future<ManagementConversationSyncResult?> syncConversation({
    required String id,
    required bool Function() isCurrent,
    required bool Function() busy,
    required bool drawnCaughtUp,
    required void Function(String id) syncDraft,
    required void Function() forgetTranscript,
    required void Function(bool changed) statusApplied,
    required void Function() markStatusVerified,
  }) async {
    final statusView = await _client.status(id);
    if (!isCurrent() || busy()) {
      refreshAgain = true;
      return null;
    }
    syncDraft(id);
    final record = managementJson(statusView['record']);
    if (record['id'] != id) {
      throw const FormatException('Management session changed');
    }
    final live = managementJson(statusView['live']);
    final gen = live['generation'] as String?;
    if ((gen != null && live['managementSessionId'] != id) ||
        (gen == null &&
            [
              'ready',
              'starting',
              'queued',
              'running',
              'cancelling',
            ].contains(live['phase']))) {
      throw const FormatException('Management generation identity mismatch');
    }
    final savedThrough = live['historySavedThroughCursor'] as int?;
    final rewound = memory.observeEpoch(
      id,
      record['historyEpoch'] as int? ?? 0,
    );
    if (rewound) {
      _resetTranscriptSync();
      forgetTranscript();
    }
    final cache = memory.cache(id);
    final beforeVersion = cache.version;
    markStatusVerified();
    // Asked several times a second, and mostly nothing is new. Everything the
    // chat draws from this answer has to count here.
    var changed =
        !fresh ||
        drawnCaughtUp != historyCaughtUp ||
        !managementSameStatus(view, statusView);
    status = live;
    view = statusView;
    fresh = true;
    // Kept until the Host reports the start, so a message sent in between
    // joins it instead of asking again.
    if (live['phase'] != 'stopped') preparing = null;
    // A verified status may carry a newer durable title while the
    // lightweight session list is throttled or temporarily unavailable.
    final revision = record['revision'];
    if (revision is int && revision >= 0) {
      final index = sessions.indexWhere((row) {
        final previous = managementJson(row['record']);
        final oldRevision = previous['revision'];
        return previous['id'] == id &&
            oldRevision is int &&
            oldRevision >= 0 &&
            revision > oldRevision;
      });
      if (index >= 0) {
        sessions = List.of(sessions);
        sessions[index] = {...sessions[index], 'record': record};
        memory.sessionSummaries = List.of(sessions);
        changed = true;
      }
    }
    if (error?.startsWith('Could not refresh Management Agent') == true) {
      error = null;
      changed = true;
    }
    statusApplied(changed);
    if (!cache.historyLoaded) {
      final page = await _client.history(id);
      if (!isCurrent()) return null;
      cache.appendTail(page);
      await reachPlace(id, isCurrent);
      if (!isCurrent()) return null;
      await readWholeTurns(id, isCurrent);
      if (!isCurrent()) return null;
      historyCaughtUp = true;
    } else if (!historyCaughtUp ||
        cache.generation != gen ||
        lastSavedCursor != savedThrough ||
        !_recent(lastHistory, 3000)) {
      historyCaughtUp = false;
      for (var i = 0; i < 4; i++) {
        final after = cache.afterSequence;
        final page = await _client.history(id, after: after);
        if (!isCurrent()) return null;
        cache.appendForward(page, after: after);
        if (page['hasMore'] != true) {
          historyCaughtUp = true;
          break;
        }
      }
    }
    if (historyCaughtUp) {
      lastHistory = DateTime.now();
      lastSavedCursor = savedThrough;
      cache.selectGeneration(gen);
      if (gen != null) {
        final scope = ManagementScope(id, gen);
        final latest = live['latestCursor'] as int? ?? 0;
        // Poll only missing live events; native replay and saved/live
        // duplicates are removed by the per-session cache.
        for (var i = 0; i < 4 && cache.liveCursor < latest; i++) {
          final after = cache.liveCursor;
          final page = await _client.events(scope, after);
          if (!isCurrent()) return null;
          cache.appendLive(page, after: after);
          if (page['hasMore'] != true) break;
        }
        if (cache.liveCursor < latest) refreshAgain = true;
      }
    } else {
      refreshAgain = true;
    }
    if (!isCurrent()) return null;
    final arrived = settleOutgoing(id, cache.messages);
    return ManagementConversationSyncResult(
      cache: cache,
      beforeVersion: beforeVersion,
      changed: changed,
      arrived: arrived,
    );
  }
}
