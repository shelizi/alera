import 'dart:async';

import 'dart:collection';
import 'dart:convert';
import 'dart:typed_data';

import 'management_waiting.dart';
import 'management_editor_context.dart';
import 'management_room_prompt.dart';
import 'management_places.dart';
import 'management_reminder.dart';
import 'management_room.dart';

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

/// A file that accompanies a message.
class ManagementAttachment {
  const ManagementAttachment({
    required this.name,
    this.path,
    this.id,
    this.image = false,
    this.bytes,
    this.ref,
    this.messageId,
    this.deleted = false,
  });

  /// A file on the computer of the Host.
  factory ManagementAttachment.file(String path) {
    final name = path
        .split(RegExp(r'[\\/]'))
        .lastWhere((part) => part.isNotEmpty, orElse: () => path);
    return ManagementAttachment(
      name: name,
      path: path,
      image: _isPicture(name),
    );
  }

  /// Content of another device, uploaded when the message is sent.
  factory ManagementAttachment.upload(String name, Uint8List bytes) =>
      ManagementAttachment(name: name, bytes: bytes, image: _isPicture(name));

  static bool _isPicture(String name) =>
      RegExp(r'\.(png|jpe?g|gif|webp)$', caseSensitive: false).hasMatch(name);

  final String name;

  /// On the computer of the Host. Phones neither see nor send paths.
  final String? path;

  /// Of a file that was uploaded to the Host.
  final String? id;
  final bool image;

  /// Content that still has to be uploaded, kept for its preview.
  final Uint8List? bytes;

  /// Names its content to the Host. Null for an older one.
  final String? ref;

  /// The message of the group chat that carries it.
  final String? messageId;

  /// True after a received peer file passed its retention window and was removed.
  final bool deleted;

  bool get ready => id != null || path != null;
  ManagementJson toRequest() => id != null ? {'id': id} : {'path': path};

  static List<ManagementAttachment> listFrom(
    Object? value, {
    String? messageId,
  }) => [
    for (final item in managementItems(value))
      if (item['name'] case final String name)
        ManagementAttachment(
          name: name,
          path: item['path'] as String?,
          id: item['id'] as String?,
          image: item['image'] == true,
          ref: item['ref'] as String?,
          messageId: messageId,
          deleted: item['deleted'] == true,
        ),
  ];
}

class ManagementAttachmentTooLarge implements Exception {
  const ManagementAttachmentTooLarge();
}

/// What a person wrote, before it is part of the conversation.
class ManagementDraftMessage {
  const ManagementDraftMessage(
    this.text, [
    this.attachments = const [],
    this.project,
  ]);
  final String text;
  final List<ManagementAttachment> attachments;

  /// What the message is about.
  final ManagementProjectRef? project;
}

typedef ManagementProjectRef = ({String id, String name});

ManagementProjectRef? managementProjectRef(Object? json) => switch (json) {
  {'id': final String id, 'name': final String name} => (id: id, name: name),
  _ => null,
};

/// How much one file changed in a tool call.
class ManagementFileChange {
  const ManagementFileChange(this.path, this.added, this.removed);
  final String path;
  final int added;
  final int removed;

  static List<ManagementFileChange> listFrom(Object? value, {int limit = 20}) =>
      [
        if (value is List)
          for (final item in value.take(limit))
            if (item case {
              'path': final String path,
              'added': final int added,
              'removed': final int removed,
            })
              ManagementFileChange(path, added, removed),
      ];
}

/// What a tool call received and produced, loaded when it is opened.
class ManagementToolDetail {
  const ManagementToolDetail({
    this.input,
    this.output,
    this.truncated = false,
    this.diffs = const [],
  });
  final String? input;
  final String? output;
  final bool truncated;
  final List<({ManagementFileChange file, String patch})> diffs;

  static ManagementToolDetail? fromJson(Object? value) {
    if (value == null) return null;
    final json = managementJson(value);
    return ManagementToolDetail(
      input: json['input'] as String?,
      output: json['output'] as String?,
      truncated: json['truncated'] == true,
      diffs: [
        for (final diff in managementItems(json['diffs']))
          for (final file in ManagementFileChange.listFrom([diff]))
            (file: file, patch: diff['patch'] as String? ?? ''),
      ],
    );
  }
}

class ManagementMessage {
  const ManagementMessage(
    this.kind,
    this.text, {
    this.tool,
    this.key,
    this.turnEnd,
    this.turnElapsed,
    this.attachments = const [],
    this.actionId,
    this.project,
    this.editorContext,
    this.sent,
    this.reminder,
    this.at,
    this.fromRoom = false,
    this.roomLead,
  });

  /// A message of a person, with what was attached to it set apart.
  factory ManagementMessage.fromUser(
    String sent, {
    String? key,
    List<ManagementAttachment> attachments = const [],
    ManagementProjectRef? project,
    DateTime? at,
    Object? origin,
  }) {
    final room = origin == 'room' ? managementRoomPromptWords(sent) : null;
    // Files without words say so to the Agent; here the files are shown.
    final onlyFiles =
        room?.words == managementRoomOnlyFiles && attachments.isNotEmpty;
    final parts = managementSplitEditorContext(
      room == null ? sent : (onlyFiles ? '' : room.words),
    );
    return ManagementMessage(
      'user',
      parts.words,
      fromRoom: room != null,
      roomLead: room?.lead,
      key: key,
      attachments: attachments,
      project: project,
      editorContext: parts.context,
      sent: sent,
      at: at,
    );
  }

  final String kind;

  /// Came from the group chat, so [sent] holds what Alera wrote around [text].
  final bool fromRoom;

  /// The lead that wrote it, when it is not from the user.
  final String? roomLead;

  /// What a message of Alera is about, on a `notice`. Null when unknown.
  final ManagementReminder? reminder;

  /// Without [editorContext].
  final String text;
  final ManagementEditorContext? editorContext;

  /// The text as it was sent, when it differs from [text].
  final String? sent;
  final ManagementToolCall? tool;

  /// First contributing event, independent of its current page position.
  final String? key;

  /// When it was sent, or when a reply began. Older Hosts do not say it, and
  /// have not kept it for what was said before they were updated.
  final DateTime? at;

  /// Why a turn ended, on the row that ends it. `end_turn` is the only normal
  /// end; `rejected` and `interrupted` come from the Host.
  final String? turnEnd;

  /// How long that turn ran. Older Hosts do not report it.
  final Duration? turnElapsed;
  final List<ManagementAttachment> attachments;

  /// The project a message of the user is about.
  final ManagementProjectRef? project;

  /// The reviewed action whose outcome this line tells. A worker that an
  /// action started has the same ID.
  final String? actionId;

  /// A message of a person, or a notice of the Host in its place.
  bool get startsTurn => kind == 'user' || kind == 'notice';

  /// Where this message is in the history of the Host.
  ({String generation, int cursor})? get place {
    final parts = key?.split(':');
    final cursor = parts?.length == 2 ? int.tryParse(parts![1]) : null;
    return cursor == null ? null : (generation: parts![0], cursor: cursor);
  }
}

/// A display-only tool summary. [ManagementToolDetail] holds the rest.
class ManagementToolCall {
  const ManagementToolCall({
    required this.key,
    required this.id,
    required this.statuses,
    required this.updates,
    this.toolKind,
    this.resultSummary,
    this.rawOutputReported = false,
    this.files = const [],
  });
  final String key;
  final String? id;
  final List<String> statuses;
  final int updates;
  final String? toolKind;
  final Map<String, int>? resultSummary;
  final bool rawOutputReported;
  final List<ManagementFileChange> files;

  /// The Agent session this call belongs to.
  String get generation => key.split(':').first;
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
        final at = event['at'];
        switch (update['sessionUpdate']) {
          case 'agent_message_chunk':
          case 'agent_thought_chunk':
            if (update['content'] is! Map) return null;
            final content = managementJson(update['content']);
            if (content['type'] != 'text' || content['text'] is! String) {
              return null;
            }
            return {
              'kind': 'update',
              'at': ?at,
              'update': {
                'sessionUpdate': update['sessionUpdate'],
                'content': {'type': 'text', 'text': content['text']},
              },
            };
          case 'tool_call':
          case 'tool_call_update':
            final kind = _toolKind(update);
            final summary = _resultSummary(update);
            return {
              'kind': 'update',
              'at': ?at,
              'update': {
                'sessionUpdate': update['sessionUpdate'],
                'toolCallId': update['toolCallId'],
                'title': update['title'],
                'status': update['status'],
                if (kind != null) 'toolKind': kind,
                if (summary != null) 'resultSummary': summary,
                if (update['files'] is List) 'files': update['files'],
                if (update['rawOutput'] != null ||
                    update['rawOutputReported'] == true)
                  'rawOutputReported': true,
              },
            };
        }
    }
    return null;
  }

  static DateTime? _saidAt(ManagementJson event) => switch (event['at']) {
    final int at when at > 0 => DateTime.fromMillisecondsSinceEpoch(at),
    _ => null,
  };

  List<ManagementMessage> get messages {
    if (_renderedVersion == _version) return _messages;
    final messages = <ManagementMessage>[];
    String? lastGeneration;
    String? lastKind;
    String? chunkKey;
    DateTime? chunkAt;
    StringBuffer? chunk;
    final tools = <String, int>{};
    final actions = <String, int>{};
    String? toolGeneration;
    void flush() {
      if (chunk != null && chunk!.isNotEmpty) {
        messages.add(
          lastKind == 'user'
              ? ManagementMessage.fromUser(
                  chunk.toString(),
                  key: chunkKey,
                  at: chunkAt,
                )
              : ManagementMessage(
                  lastKind!,
                  chunk.toString(),
                  key: chunkKey,
                  at: chunkAt,
                ),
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
        at: prior == null ? _saidAt(e.event) : prior.at,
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
          files: update['files'] is List
              ? ManagementFileChange.listFrom(update['files'])
              : old?.files ?? const [],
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
      chunkAt = _saidAt(event.event);
      chunk = StringBuffer(value);
    }

    for (final e in [..._saved.values, ..._live.values]) {
      final event = e.event;
      // A message read during a turn leaves the tools of that turn running.
      if (toolGeneration != e.generation ||
          event['kind'] == 'userPrompt' && event['joined'] != true) {
        tools.clear();
        toolGeneration = e.generation;
      }
      switch (event['kind']) {
        case 'userPrompt':
          final attachments = ManagementAttachment.listFrom(
            event['attachments'],
          );
          final project = managementProjectRef(event['project']);
          final text = event['text'];
          // A message of the group chat is taken apart below.
          if (attachments.isEmpty &&
              project == null &&
              event['origin'] != 'room') {
            if (event['origin'] != 'wake') {
              add(e, 'user', text);
            } else if (text is String && text.isNotEmpty) {
              flush();
              messages.add(
                ManagementMessage(
                  'notice',
                  text,
                  key: '${e.generation}:${e.cursor}',
                  at: _saidAt(event),
                  reminder: ManagementReminder.read(event['wake'], text),
                ),
              );
            }
          } else {
            flush();
            messages.add(
              ManagementMessage.fromUser(
                event['text'] as String? ?? '',
                key: '${e.generation}:${e.cursor}',
                attachments: attachments,
                project: project,
                at: _saidAt(event),
                origin: event['origin'],
              ),
            );
          }
        case 'update':
          if (event['update'] is! Map) break;
          final update = managementJson(event['update']);
          switch (update['sessionUpdate']) {
            case 'agent_message_chunk':
            case 'agent_thought_chunk':
              if (update['content'] is Map) {
                add(
                  e,
                  update['sessionUpdate'] == 'agent_thought_chunk'
                      ? 'thought'
                      : 'assistant',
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
          // What became of it later belongs to the line it already has.
          final action = event['actionId'] as String?;
          final index = actions[action];
          final line = ManagementMessage(
            'status',
            'Management action: ${event['status']}',
            key: index == null
                ? '${e.generation}:${e.cursor}'
                : messages[index].key,
            actionId: action,
          );
          if (index != null) {
            messages[index] = line;
            break;
          }
          flush();
          if (action != null) actions[action] = messages.length;
          messages.add(line);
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
  ManagementOutgoing(
    this.text,
    Iterable<ManagementMessage> before, [
    this.attachments = const [],
    this.project,
  ]) : _known = {
         for (final message in before)
           if (message.kind == 'user') ?message.key,
       };
  final String text;
  final List<ManagementAttachment> attachments;
  final ManagementProjectRef? project;
  final Set<String> _known;
  DateTime? acceptedAt;

  bool arrivedIn(List<ManagementMessage> messages) => messages.any(
    (message) =>
        message.kind == 'user' &&
        (message.sent ?? message.text) == text &&
        !_known.contains(message.key),
  );
}

/// Follow-ups written while a turn runs. They are sent one by one after normal
/// turn ends, and wait for a person after any other end.
class ManagementPromptQueue {
  static const limit = 20;
  final _items = <ManagementDraftMessage>[];
  bool paused = false;

  /// The first message interrupts the running turn, so the end of that turn
  /// is no reason to pause.
  bool interrupting = false;

  List<ManagementDraftMessage> get items => List.unmodifiable(_items);
  bool get isEmpty => _items.isEmpty;

  /// What a working Agent can get right now. A command has to wait, because
  /// among other messages the Agent would not see that it is one.
  ManagementDraftMessage? takeForNow() {
    if (paused || interrupting) return null;
    final at = _items.indexWhere((item) => !item.text.startsWith('/'));
    return at < 0 ? null : removeAt(at);
  }

  bool get isFull => _items.length >= limit;

  void add(ManagementDraftMessage message) {
    if (!isFull) _items.add(message);
  }

  void moveToFront(int index) => _items.insert(0, _items.removeAt(index));

  /// Puts a message that could not be sent back where it came from.
  void restore(ManagementDraftMessage message, {bool pause = true}) {
    _items.insert(0, message);
    paused = pause;
    interrupting = false;
  }

  void clear() {
    _items.clear();
    paused = false;
    interrupting = false;
  }

  ManagementDraftMessage removeAt(int index) {
    final message = _items.removeAt(index);
    if (index == 0) interrupting = false;
    if (_items.isEmpty) paused = false;
    return message;
  }
}

class _Conversations {
  List<ManagementJson> summaries = const [];
  bool includeArchived = false;
  ManagementJson? pendingCreate;
  final caches = LinkedHashMap<String, ManagementSessionCache>();
  final drafts = <String, String>{};
  final attachments = <String, List<ManagementAttachment>>{};
  final projects = <String, ManagementProjectRef>{};
  final epochs = <String, int>{};
  final historyOrigins = <String, String>{};
  final prompts = <String, ManagementPendingPrompt>{};
  final outgoing = <String, ManagementOutgoing>{};
  final queues = <String, ManagementPromptQueue>{};
  final readingBack = <String>{};
  String roomDraft = '';
  List<ManagementAttachment> roomAttachments = const [];
  final roomChoices = <String, ManagementRoomChoices>{};
  final roomOutgoing = <ManagementRoomOutgoing>[];
  final roomAnswers = <String, ManagementWaitingAnswer>{};
  ManagementPlaceStore? waitingStore;
  String owner = '';
  Future<void> waitingReady = Future.value();
  Future<void> saving = Future.value();
  int cleared = 0;
  String? wantedMessage;
}

/// View-local data is retained while the panel is collapsed, but belongs
/// to one Host connection. No selection is persisted back to the Host.
class ManagementSessionMemory {
  ManagementSessionMemory({this.maxCachedSessions = 4})
    : assert(maxCachedSessions > 0),
      places = ManagementPlaces(),
      _conversations = _Conversations();

  /// For a second view. It shows something else, but what is known and written
  /// in a conversation is the same in both.
  ManagementSessionMemory.beside(ManagementSessionMemory other)
    : maxCachedSessions = other.maxCachedSessions,
      places = ManagementPlaces.beside(other.places),
      _conversations = other._conversations;
  final int maxCachedSessions;
  final _Conversations _conversations;
  LinkedHashMap<String, ManagementSessionCache> get _caches =>
      _conversations.caches;
  Map<String, String> get _drafts => _conversations.drafts;
  Map<String, List<ManagementAttachment>> get _attachments =>
      _conversations.attachments;
  Map<String, int> get _epochs => _conversations.epochs;
  Map<String, String> get _historyOrigins => _conversations.historyOrigins;
  Map<String, ManagementPendingPrompt> get _prompts => _conversations.prompts;
  Map<String, ManagementOutgoing> get _outgoing => _conversations.outgoing;
  Map<String, ManagementPromptQueue> get _queues => _conversations.queues;
  Set<String> get _readingBack => _conversations.readingBack;
  String? selectedId;

  /// The group on screen instead of a chat. Empty for all groups.
  String? selectedRoom;

  /// A message a link of a chat leads to. The group chat goes to it when it is
  /// shown next.
  void wantMessage(String id) => _conversations.wantedMessage = id;
  String? takeWantedMessage() {
    final id = _conversations.wantedMessage;
    _conversations.wantedMessage = null;
    return id;
  }

  /// Where someone was in each chat. Whoever was at the end of the group chat
  /// has none there, because the Host knows what they have read.
  final ManagementPlaces places;
  String get roomDraft => _conversations.roomDraft;
  set roomDraft(String value) => _conversations.roomDraft = value;

  /// What is chosen for a question of the group chat and not sent yet.
  ManagementRoomChoices roomChoices(String message, int questions) =>
      _conversations.roomChoices.putIfAbsent(message, () {
        final choices = ManagementRoomChoices(questions);
        // An answer that waits shows what was chosen, also after a restart.
        if (_conversations.roomAnswers[message] case final waiting?
            when waiting.choices.length == questions) {
          for (var at = 0; at < questions; at++) {
            choices.chosen[at].addAll(waiting.choices[at]);
            if (waiting.own.elementAtOrNull(at) case final own?) {
              choices.other[at] = true;
              choices.own[at] = own;
            }
          }
        }
        return choices;
      });
  void forgetRoomChoices(String message) =>
      _conversations.roomChoices.remove(message);
  List<ManagementAttachment> get roomAttachments =>
      _conversations.roomAttachments;
  set roomAttachments(List<ManagementAttachment> value) =>
      _conversations.roomAttachments = List.unmodifiable(value);

  /// Sent in the group chat and not confirmed. It outlives the view.
  List<ManagementRoomOutgoing> get roomOutgoing => _conversations.roomOutgoing;

  /// Answers that wait for the Host, by question. They outlive the view.
  Map<String, ManagementWaitingAnswer> get roomAnswers =>
      _conversations.roomAnswers;

  /// Keeps [roomOutgoing] over a restart. What [owner] did not write is not
  /// brought back, so nobody gets the messages of another account or pairing.
  void keepWaitingIn(ManagementPlaceStore store, {required String owner}) {
    final kept = _conversations;
    kept.waitingStore = store;
    kept.owner = owner;
    final cleared = kept.cleared;
    kept.waitingReady = () async {
      try {
        final saved = await store.load();
        final restored = managementDecodeWaiting(owner, saved);
        final answers = managementDecodeWaitingAnswers(owner, saved);
        // Access went while they were read.
        if (cleared != kept.cleared) return;
        final known = {for (final message in kept.roomOutgoing) message.id};
        kept.roomOutgoing.insertAll(0, [
          for (final message in restored)
            if (!known.contains(message.id)) message,
        ]);
        for (final answer in answers) {
          kept.roomAnswers.putIfAbsent(answer.questionId, () => answer);
          // Built before they were read, it would show nothing chosen.
          kept.roomChoices.remove(answer.questionId);
        }
      } on Object {
        // Nothing waits then.
      }
    }();
  }

  /// Leaves what was written down where it is, for a view that only goes away.
  void stopKeepingWaiting() => _conversations.waitingStore = null;

  /// Until then messages of an earlier start may still turn up.
  Future<void> get waitingReady => _conversations.waitingReady;

  /// True when the words are kept and files were left out for lack of room.
  Future<bool> saveWaiting() {
    final kept = _conversations;
    final store = kept.waitingStore;
    if (store == null) return Future.value(false);
    // One after the other, and never before what was kept is read.
    final saved = kept.saving.then((_) async {
      await kept.waitingReady;
      try {
        await store.save(
          managementEncodeWaiting(
            kept.owner,
            kept.roomOutgoing,
            kept.roomAnswers.values,
          ),
        );
      } on ManagementFilesNotKept {
        return true;
      } on Object {
        // It stays in memory and goes out unless the app is closed.
      }
      return false;
    });
    kept.saving = saved;
    return saved;
  }

  List<ManagementJson> get sessionSummaries => _conversations.summaries;
  set sessionSummaries(List<ManagementJson> value) =>
      _conversations.summaries = value;
  bool get includeArchived => _conversations.includeArchived;
  set includeArchived(bool value) => _conversations.includeArchived = value;

  /// The unsent text of every conversation that has some.
  Map<String, String> get unsentTexts => {
    for (final MapEntry(:key, :value) in _drafts.entries)
      if (value.isNotEmpty) key: value,
  };

  /// Text written and not sent, in the group chat or a conversation.
  bool get hasUnsentText =>
      _conversations.roomDraft.isNotEmpty ||
      _drafts.values.any((text) => text.isNotEmpty);

  /// What only lives in memory: attachments, choices, and messages that were
  /// sent or queued and not confirmed.
  bool get hasUnsentWork =>
      _conversations.roomAttachments.isNotEmpty ||
      _conversations.roomOutgoing.isNotEmpty ||
      _conversations.pendingCreate != null ||
      _attachments.values.any((files) => files.isNotEmpty) ||
      _outgoing.isNotEmpty ||
      _prompts.isNotEmpty ||
      _queues.values.any((queue) => !queue.isEmpty) ||
      _conversations.roomChoices.values.any(
        (choices) =>
            choices.chosen.any((chosen) => chosen.isNotEmpty) ||
            choices.own.any((own) => own.isNotEmpty),
      );

  ManagementJson? get pendingCreate => _conversations.pendingCreate;
  set pendingCreate(ManagementJson? value) =>
      _conversations.pendingCreate = value;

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

  /// Messages were taken back when the epoch of a conversation grew. What is
  /// cached no longer matches it, so it is read again from the start.
  bool observeEpoch(String id, int epoch) {
    final known = _epochs[id];
    _epochs[id] = epoch;
    if (known == null || known == epoch) return false;
    _caches.remove(id);
    _historyOrigins.remove(id);
    places.setChat(id, null);
    _readingBack.remove(id);
    return true;
  }

  List<ManagementAttachment> attachments(String id) =>
      _attachments[id] ?? const [];
  void saveAttachments(String id, List<ManagementAttachment> value) =>
      value.isEmpty
      ? _attachments.remove(id)
      : _attachments[id] = List.unmodifiable(value);

  /// The project the unsent message is about.
  ManagementProjectRef? project(String id) => _conversations.projects[id];
  void saveProject(String id, ManagementProjectRef? value) => value == null
      ? _conversations.projects.remove(id)
      : _conversations.projects[id] = value;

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

  String? historyOrigin(String id) => _historyOrigins[id];
  void saveHistoryOrigin(String id, String key) => _historyOrigins[id] = key;

  /// The places stay, so whoever is let in again goes on where they were.
  void clear() {
    _caches.clear();
    _drafts.clear();
    _attachments.clear();
    _conversations.projects.clear();
    _epochs.clear();
    _historyOrigins.clear();
    _prompts.clear();
    _outgoing.clear();
    _queues.clear();
    _readingBack.clear();
    _conversations.roomChoices.clear();
    // Whoever lost access must not have anything sent in their name later.
    _conversations.roomOutgoing.clear();
    _conversations.roomAnswers.clear();
    _conversations.roomDraft = '';
    _conversations.roomAttachments = const [];
    _conversations.cleared++;
    unawaited(saveWaiting());
    selectedId = null;
    sessionSummaries = const [];
    includeArchived = false;
    pendingCreate = null;
  }
}
