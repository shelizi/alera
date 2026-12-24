import 'dart:collection';
import 'dart:convert';

typedef ManagementJson = Map<String, Object?>;

ManagementJson managementJson(Object? value) {
  if (value is! Map) throw const FormatException('Invalid management response');
  return Map<String, Object?>.from(value);
}

List<ManagementJson> managementItems(Object? value) =>
    value is List ? value.map(managementJson).toList() : [];

List<ManagementJson> _requiredItems(Object? value) {
  if (value is! List) throw const FormatException('Invalid management items');
  return value.map(managementJson).toList();
}

int _integer(Object? value, String field, {int min = 0}) {
  if (value is! int || value < min) throw FormatException('Invalid $field');
  return value;
}

/// Execution targets are immutable. A UI selection is not an authorization
/// proof. Both identifiers must accompany every live request.
class ManagementScope {
  const ManagementScope(this.sessionId, this.generation);
  final String sessionId;
  final String generation;
  ManagementJson get fields => {
    'managementSessionId': sessionId,
    'generation': generation,
  };
}

class ManagementMessage {
  const ManagementMessage(
    this.kind,
    this.text, {
    this.tool,
    this.key,
    this.turnEnd,
    this.turnElapsed,
  });
  final String kind;
  final String text;
  final ManagementToolCall? tool;

  /// First contributing event, independent of its current page position.
  final String? key;

  /// Why a turn ended, on the row that ends it. `end_turn` is the only normal
  /// end; `rejected` and `interrupted` come from the Host.
  final String? turnEnd;

  /// How long that turn ran. Older Hosts do not report it.
  final Duration? turnElapsed;
}

/// A display-only tool summary. Never includes ACP raw input/output.
class ManagementToolCall {
  const ManagementToolCall({
    required this.key,
    required this.id,
    required this.statuses,
    required this.updates,
    this.toolKind,
    this.resultSummary,
    this.rawOutputReported = false,
  });
  final String key;
  final String? id;
  final List<String> statuses;
  final int updates;
  final String? toolKind;
  final Map<String, int>? resultSummary;
  final bool rawOutputReported;
  String? get status => statuses.lastOrNull;
}

const _toolKinds = {
  'read',
  'edit',
  'delete',
  'move',
  'search',
  'execute',
  'think',
  'fetch',
  'switch_mode',
  'other',
};
const _resultKeys = ['text', 'diff', 'terminal', 'other'];
String? _toolKind(ManagementJson update) {
  final value = update['kind'] ?? update['toolKind'];
  return value is String && _toolKinds.contains(value) ? value : null;
}

Map<String, int>? _resultSummary(ManagementJson update) {
  final content = update['content'];
  if (content is List) {
    final counts = {for (final key in _resultKeys) key: 0};
    for (final item in content) {
      final type = item is Map ? item['type'] : null;
      final nested = item is Map ? item['content'] : null;
      final key = type == 'content' && nested is Map && nested['type'] == 'text'
          ? 'text'
          : type == 'diff'
          ? 'diff'
          : type == 'terminal'
          ? 'terminal'
          : 'other';
      if (counts[key]! < 65535) counts[key] = counts[key]! + 1;
    }
    return counts;
  }
  final summary = update['resultSummary'];
  if (summary is! Map) return null;
  final counts = <String, int>{};
  for (final key in _resultKeys) {
    final count = summary[key];
    if (count is! int || count < 0 || count > 65535) return null;
    counts[key] = count;
  }
  return counts;
}

typedef _EventKey = (String, int);

class _Event {
  _Event(this.generation, this.cursor, this.event, {this.sequence})
    : chars = jsonEncode(event).length;
  final String generation;
  final int cursor;
  final int? sequence;
  final ManagementJson event;
  final int chars;
  _EventKey get key => (generation, cursor);
}

/// Pure Dart, per-Host/per-session cache shared by Classic and mobile.
/// Persistent pages use sequence; live pages use generation+cursor.
/// The same event can be observed by both streams and is displayed once.
/// Pending permission/action controls are deliberately *not* cached here.
class ManagementSessionCache {
  ManagementSessionCache(
    this.sessionId, {
    this.maxEvents = 4096,
    this.maxChars = 4 * 1024 * 1024,
  }) : assert(maxEvents > 0),
       assert(maxChars > 0);

  final String sessionId;
  final int maxEvents;
  final int maxChars;
  final _saved = SplayTreeMap<int, _Event>();
  final _savedKeys = <_EventKey, int>{};
  final _live = SplayTreeMap<int, _Event>();
  int _chars = 0;
  String? _generation;
  int _liveCursor = 0;
  int _afterSequence = 0;
  bool _historyLoaded = false;
  bool _hasOlder = false;
  bool _historyPruned = false;
  bool _historyGap = false;
  bool _localLimit = false;
  int _version = 0;
  int _renderedVersion = -1;
  List<ManagementMessage> _messages = const [];

  String? get generation => _generation;
  int get liveCursor => _liveCursor;
  int get afterSequence => _afterSequence;
  int? get beforeSequence => _saved.isEmpty ? null : _saved.firstKey();
  bool get historyLoaded => _historyLoaded;
  bool get hasOlder => _hasOlder && beforeSequence != null && !_localLimit;
  bool get historyPruned => _historyPruned;
  bool get historyGap => _historyGap;
  bool get localLimit => _localLimit;
  int get version => _version;
  int get eventCount => _saved.length + _live.length;

  void _changed() => _version++;

  int durableCursor(String generation) {
    var cursor = 0;
    for (final e in _saved.values) {
      if (e.generation == generation && e.cursor > cursor) cursor = e.cursor;
    }
    return cursor;
  }

  /// Call after the durable stream has been caught up for the session.
  /// Do not silently relabel unsaved events from an interrupted generation.
  void selectGeneration(String? generation) {
    if (_generation == generation) return;
    if (_live.isNotEmpty) {
      _historyGap = true;
      for (final event in _live.values) {
        _chars -= event.chars;
      }
      _live.clear();
    }
    _generation = generation;
    _liveCursor = generation == null ? 0 : durableCursor(generation);
    _changed();
  }

  List<_Event> _parseStored(ManagementJson page) {
    if (page['managementSessionId'] != sessionId) {
      throw const FormatException('Management session changed');
    }
    var previous = 0;
    final keys = <_EventKey>{};
    final events = <_Event>[];
    for (final row in _requiredItems(page['items'])) {
      final seq = _integer(row['sequence'], 'sequence', min: 1);
      final cursor = _integer(row['cursor'], 'cursor', min: 1);
      final generation = row['generation'];
      if (seq <= previous || generation is! String || generation.isEmpty) {
        throw const FormatException('Invalid stored history order');
      }
      final event = _Event(
        generation,
        cursor,
        managementJson(row['event']),
        sequence: seq,
      );
      if (!keys.add(event.key)) {
        throw const FormatException('Duplicate stored history key');
      }
      final existing = _saved[seq];
      final existingSeq = _savedKeys[event.key];
      if ((existing != null &&
              (existing.key != event.key ||
                  jsonEncode(existing.event) != jsonEncode(event.event))) ||
          (existingSeq != null && existingSeq != seq)) {
        throw const FormatException('Conflicting stored history event');
      }
      events.add(event);
      previous = seq;
    }
    return events;
  }

  void _insertStored(_Event event) {
    final seq = event.sequence!;
    if (_saved.containsKey(seq)) return;
    _saved[seq] = event;
    _savedKeys[event.key] = seq;
    _chars += event.chars;
    if (_generation == event.generation) {
      final duplicate = _live.remove(event.cursor);
      if (duplicate != null) _chars -= duplicate.chars;
      if (event.cursor > _liveCursor) _liveCursor = event.cursor;
    }
  }

  void _trim() {
    while (eventCount > maxEvents || _chars > maxChars) {
      if (_saved.isNotEmpty) {
        final event = _saved.remove(_saved.firstKey())!;
        _savedKeys.remove(event.key);
        _chars -= event.chars;
        _hasOlder = true;
      } else if (_live.isNotEmpty) {
        _chars -= _live.remove(_live.firstKey())!.chars;
        _historyGap = true;
      } else {
        break;
      }
      _localLimit = true;
    }
  }

  /// Initial tail or explicitly requested older page, chronological order.
  void appendTail(ManagementJson page, {int? before}) {
    final events = _parseStored(page);
    if (before == null ? _historyLoaded : before != beforeSequence) {
      throw const FormatException('Stale management history request');
    }
    if (before != null && events.any((e) => e.sequence! >= before)) {
      throw const FormatException('Invalid older history page');
    }
    final first = events.isEmpty ? null : events.first.sequence;
    final last = events.isEmpty ? null : events.last.sequence;
    if (page['nextBeforeSequence'] != first ||
        page['latestSequence'] != last ||
        (page['hasOlder'] == true && events.isEmpty)) {
      throw const FormatException('Invalid history tail cursor');
    }
    if (before != null &&
        (eventCount + events.length > maxEvents ||
            _chars + events.fold<int>(0, (sum, e) => sum + e.chars) >
                maxChars)) {
      _localLimit = true;
      _changed();
      return;
    }
    for (final event in events) {
      _insertStored(event);
    }
    if (before == null) {
      _historyLoaded = true;
      _afterSequence = last ?? 0;
    }
    _hasOlder = page['hasOlder'] == true;
    _historyPruned |= page['historyPruned'] == true;
    _trim();
    _changed();
  }

  /// Forward catch-up from the latest known durable sequence. The global
  /// SQLite sequence may contain gaps belonging to other sessions.
  void appendForward(ManagementJson page, {required int after}) {
    if (!_historyLoaded || after != _afterSequence) {
      throw const FormatException('Stale management history request');
    }
    final events = _parseStored(page);
    if (events.any((e) => e.sequence! <= after)) {
      throw const FormatException('Invalid forward history page');
    }
    final next = events.isEmpty ? after : events.last.sequence!;
    if (page['nextSequence'] != next ||
        (page['hasMore'] == true && events.isEmpty)) {
      throw const FormatException('Invalid forward history cursor');
    }
    final wasPruned = _historyPruned;
    for (final event in events) {
      _insertStored(event);
    }
    _afterSequence = next;
    _historyPruned |= page['historyPruned'] == true;
    _trim();
    if (events.isNotEmpty || wasPruned != _historyPruned) _changed();
  }

  /// Validates the entire live page before applying it. Stored events may
  /// have advanced the live cursor while a client was disconnected.
  void appendLive(ManagementJson page, {required int after}) {
    final generation = _generation;
    if (generation == null ||
        page['generation'] != generation ||
        after != _liveCursor) {
      throw const FormatException('Stale management generation or cursor');
    }
    final next = _integer(page['nextCursor'], 'nextCursor');
    final first = _integer(page['firstCursor'], 'firstCursor', min: 1);
    final latest = _integer(page['latestCursor'], 'latestCursor');
    final gap = page['historyGap'] == true;
    if (next < after || next > latest || gap != (after + 1 < first)) {
      throw const FormatException('Invalid live cursor');
    }
    var previous = gap ? first - 1 : after;
    final events = <_Event>[];
    for (final row in _requiredItems(page['items'])) {
      final cursor = _integer(row['cursor'], 'cursor', min: 1);
      if (cursor != previous + 1) {
        throw const FormatException('Noncontiguous live management history');
      }
      final event = _project(managementJson(row['event']));
      if (event != null && !_savedKeys.containsKey((generation, cursor))) {
        events.add(_Event(generation, cursor, event));
      }
      previous = cursor;
    }
    if (next != previous || (page['hasMore'] == true && next >= latest)) {
      throw const FormatException('Invalid next live cursor');
    }
    if (gap) _historyGap = true;
    for (final event in events) {
      final prior = _live[event.cursor];
      if (prior != null) _chars -= prior.chars;
      _live[event.cursor] = event;
      _chars += event.chars;
    }
    _liveCursor = next;
    _trim();
    if (events.isNotEmpty || gap) _changed();
  }

  // ACP replay is not a new turn. Match the Host's durable projection.
  // Do not retain raw tool input/output, permission contents or credentials.
  static ManagementJson? _project(ManagementJson event) {
    switch (event['kind']) {
      case 'userPrompt':
      case 'promptFinished':
      case 'promptRejected':
      case 'turnInterrupted':
      case 'omitted':
      case 'historyGap':
      case 'managementActionResult':
      case 'permissionCancelled':
        return event;
      case 'update':
        if (event['replay'] == true || event['update'] is! Map) return null;
        final update = managementJson(event['update']);
        switch (update['sessionUpdate']) {
          case 'agent_message_chunk':
            if (update['content'] is! Map) return null;
            final content = managementJson(update['content']);
            if (content['type'] != 'text' || content['text'] is! String) {
              return null;
            }
            return {
              'kind': 'update',
              'update': {
                'sessionUpdate': 'agent_message_chunk',
                'content': {'type': 'text', 'text': content['text']},
              },
            };
          case 'tool_call':
          case 'tool_call_update':
            final kind = _toolKind(update);
            final summary = _resultSummary(update);
            return {
              'kind': 'update',
              'update': {
                'sessionUpdate': update['sessionUpdate'],
                'toolCallId': update['toolCallId'],
                'title': update['title'],
                'status': update['status'],
                if (kind != null) 'toolKind': kind,
                if (summary != null) 'resultSummary': summary,
                if (update['rawOutput'] != null ||
                    update['rawOutputReported'] == true)
                  'rawOutputReported': true,
              },
            };
        }
    }
    return null;
  }

  List<ManagementMessage> get messages {
    if (_renderedVersion == _version) return _messages;
    final messages = <ManagementMessage>[];
    String? lastGeneration;
    String? lastKind;
    String? chunkKey;
    StringBuffer? chunk;
    final tools = <String, int>{};
    String? toolGeneration;
    void flush() {
      if (chunk != null && chunk!.isNotEmpty) {
        messages.add(
          ManagementMessage(lastKind!, chunk.toString(), key: chunkKey),
        );
      }
      chunk = null;
      lastKind = null;
      chunkKey = null;
    }

    void addTool(_Event e, ManagementJson update) {
      flush();
      final rawId = update['toolCallId'];
      final id = rawId is String && rawId.isNotEmpty && rawId.length <= 512
          ? rawId
          : null;
      final index = id == null ? null : tools[id];
      final prior = index == null ? null : messages[index];
      final old = prior?.tool;
      final statuses = [...?old?.statuses];
      final status = update['status'];
      if (status is String &&
          status.isNotEmpty &&
          status.length <= 80 &&
          statuses.lastOrNull != status) {
        statuses.add(status);
        if (statuses.length > 12) statuses.removeAt(0);
      }
      final rawTitle = update['title'];
      final title = rawTitle is String && rawTitle.trim().isNotEmpty
          ? rawTitle
          : prior?.text ?? 'Tool call';
      final message = ManagementMessage(
        'tool',
        title,
        key: old?.key ?? '${e.generation}:${e.cursor}',
        tool: ManagementToolCall(
          key: old?.key ?? '${e.generation}:${e.cursor}',
          id: id,
          statuses: List.unmodifiable(statuses),
          updates: (old?.updates ?? 0) + 1,
          toolKind: _toolKind(update) ?? old?.toolKind,
          resultSummary: _resultSummary(update) ?? old?.resultSummary,
          rawOutputReported:
              update['rawOutputReported'] == true ||
              (old?.rawOutputReported ?? false),
        ),
      );
      if (index == null) {
        if (id != null) tools[id] = messages.length;
        messages.add(message);
      } else {
        messages[index] = message;
      }
    }

    void addTurnEnd(_Event event, String text, String reason) {
      flush();
      final elapsed = event.event['elapsedMs'];
      messages.add(
        ManagementMessage(
          'status',
          text,
          key: '${event.generation}:${event.cursor}',
          turnEnd: reason,
          turnElapsed: elapsed is int && elapsed >= 0
              ? Duration(milliseconds: elapsed)
              : null,
        ),
      );
    }

    void add(_Event event, String kind, Object? value, {bool merge = false}) {
      if (value is! String || value.isEmpty) return;
      if (merge &&
          lastGeneration == event.generation &&
          lastKind == kind &&
          chunk != null &&
          chunk!.length + value.length <= 65536) {
        chunk!.write(value);
        return;
      }
      flush();
      lastGeneration = event.generation;
      lastKind = kind;
      chunkKey = '${event.generation}:${event.cursor}';
      chunk = StringBuffer(value);
    }

    for (final e in [..._saved.values, ..._live.values]) {
      final event = e.event;
      if (toolGeneration != e.generation || event['kind'] == 'userPrompt') {
        tools.clear();
        toolGeneration = e.generation;
      }
      switch (event['kind']) {
        case 'userPrompt':
          add(e, 'user', event['text']);
        case 'update':
          if (event['update'] is! Map) break;
          final update = managementJson(event['update']);
          switch (update['sessionUpdate']) {
            case 'agent_message_chunk':
              if (update['content'] is Map) {
                add(
                  e,
                  'assistant',
                  managementJson(update['content'])['text'],
                  merge: true,
                );
              }
            case 'tool_call':
            case 'tool_call_update':
              addTool(e, update);
          }
        case 'promptFinished':
          addTurnEnd(
            e,
            'Turn: ${event['stopReason']}',
            event['stopReason']?.toString() ?? 'unknown',
          );
        case 'promptRejected':
          addTurnEnd(e, 'Prompt rejected (${event['code']})', 'rejected');
        case 'turnInterrupted':
          addTurnEnd(
            e,
            'Turn interrupted; outcome unknown. Verify before retrying.',
            'interrupted',
          );
        case 'managementActionResult':
          add(e, 'status', 'Management action: ${event['status']}');
        case 'historyGap':
        case 'omitted':
          add(e, 'status', 'Part of the conversation is unavailable.');
        case 'permissionCancelled':
          add(e, 'status', 'Agent permission cancelled.');
      }
    }
    flush();
    _messages = List.unmodifiable(messages);
    _renderedVersion = _version;
    return _messages;
  }
}

/// Local prompt admission survives collapse and uncertain network outcomes.
class ManagementPendingPrompt {
  ManagementPendingPrompt(this.scope, this.text);
  final ManagementScope scope;
  final String text;
  bool uncertain = false;
}

/// A message that left the composer but is not in the transcript yet.
class ManagementOutgoing {
  ManagementOutgoing(this.text, Iterable<ManagementMessage> before)
    : _known = {
        for (final message in before)
          if (message.kind == 'user') ?message.key,
      };
  final String text;
  final Set<String> _known;
  DateTime? acceptedAt;

  bool arrivedIn(List<ManagementMessage> messages) => messages.any(
    (message) =>
        message.kind == 'user' &&
        message.text == text &&
        !_known.contains(message.key),
  );
}

/// Follow-ups written while a turn runs. They are sent one by one after normal
/// turn ends, and wait for a person after any other end.
class ManagementPromptQueue {
  static const limit = 20;
  final _items = <String>[];
  bool paused = false;

  List<String> get items => List.unmodifiable(_items);
  bool get isEmpty => _items.isEmpty;
  bool get isFull => _items.length >= limit;

  void add(String text) {
    if (!isFull) _items.add(text);
  }

  /// Puts a message that could not be sent back where it came from.
  void restore(String text) {
    _items.insert(0, text);
    paused = true;
  }

  String removeAt(int index) {
    final text = _items.removeAt(index);
    if (_items.isEmpty) paused = false;
    return text;
  }
}

/// View-local data is retained while the panel is collapsed, but belongs
/// to one Host connection. No selection is persisted back to the Host.
class ManagementSessionMemory {
  ManagementSessionMemory({this.maxCachedSessions = 4})
    : assert(maxCachedSessions > 0);
  final int maxCachedSessions;
  final _caches = LinkedHashMap<String, ManagementSessionCache>();
  final _drafts = <String, String>{};
  final _scrolls = <String, double>{};
  final _historyOrigins = <String, String>{};
  final _prompts = <String, ManagementPendingPrompt>{};
  final _outgoing = <String, ManagementOutgoing>{};
  final _queues = <String, ManagementPromptQueue>{};
  final _readingBack = <String>{};
  String? selectedId;
  List<ManagementJson> sessionSummaries = const [];
  bool includeArchived = false;
  ManagementJson? pendingCreate;

  ManagementSessionCache cache(String id) {
    final cached = _caches.remove(id) ?? ManagementSessionCache(id);
    _caches[id] = cached;
    while (_caches.length > maxCachedSessions) {
      final evicted = _caches.keys.first;
      _caches.remove(evicted);
      _historyOrigins.remove(evicted);
    }
    return cached;
  }

  String draft(String id) => _drafts[id] ?? '';
  ManagementPendingPrompt? pendingPrompt(String id) => _prompts[id];
  ManagementPendingPrompt? beginPrompt(ManagementScope scope, String text) {
    if (_prompts.containsKey(scope.sessionId)) return null;
    final pending = ManagementPendingPrompt(scope, text);
    _prompts[scope.sessionId] = pending;
    return pending;
  }

  void finishPrompt(ManagementPendingPrompt pending, {required bool accepted}) {
    final id = pending.scope.sessionId;
    if (!identical(_prompts[id], pending)) return;
    if (!accepted) {
      pending.uncertain = true;
      return;
    }
    _prompts.remove(id);
    if (draft(id) == pending.text) saveDraft(id, '');
  }

  void acknowledgeUnknownPrompt(String id) {
    if (_prompts[id]?.uncertain == true) _prompts.remove(id);
  }

  void saveDraft(String id, String value) {
    if (value.isEmpty) {
      _drafts.remove(id);
    } else {
      _drafts[id] = value.length <= 65536 ? value : value.substring(0, 65536);
    }
  }

  /// The message being handed to the Agent, shown before the Host confirms it.
  ManagementOutgoing? outgoing(String id) => _outgoing[id];
  void setOutgoing(String id, ManagementOutgoing? value) {
    if (value == null) {
      _outgoing.remove(id);
    } else {
      _outgoing[id] = value;
    }
  }

  ManagementPromptQueue queue(String id) =>
      _queues[id] ??= ManagementPromptQueue();

  /// Whether the transcript stays at its newest message. A reader who scrolled
  /// up keeps their place instead.
  bool followsEnd(String id) => !_readingBack.contains(id);
  void saveFollowsEnd(String id, bool follows) =>
      follows ? _readingBack.remove(id) : _readingBack.add(id);

  double? scroll(String id) => _scrolls[id];
  void saveScroll(String id, double offset) {
    if (offset.isFinite) _scrolls[id] = offset;
  }

  String? historyOrigin(String id) => _historyOrigins[id];
  void saveHistoryOrigin(String id, String key) => _historyOrigins[id] = key;

  void clear() {
    _caches.clear();
    _drafts.clear();
    _scrolls.clear();
    _historyOrigins.clear();
    _prompts.clear();
    _outgoing.clear();
    _queues.clear();
    _readingBack.clear();
    selectedId = null;
    sessionSummaries = const [];
    includeArchived = false;
    pendingCreate = null;
  }
}
