import 'dart:async';
import 'dart:convert';

import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:flutter/foundation.dart';
import 'package:uuid/uuid.dart';

/// Which Agent, model and thinking level a request should use.
typedef EditorAssistChoice = ({
  String? provider,
  String? model,
  String? thinking,

  /// The model is for one request, after which the earlier one comes back.
  bool once,
});

class EditorAssistRequest {
  EditorAssistRequest({
    required this.tabId,
    required this.words,
    required this.choice,
    required this.compose,
    required this.forget,
    this.restoreDraft,
  });

  final String tabId;
  final String words;
  final EditorAssistChoice choice;

  /// Adds what the editor showed when the request was made. The argument is
  /// the key under which the receiver keeps what it gets.
  final String Function(String key) compose;
  final void Function(String key) forget;
  final VoidCallback? restoreDraft;
}

class _MissingManagementAgent extends StateError {
  _MissingManagementAgent() : super('Choose a management Agent.');
}

/// The requests of the prompt box of one worktree, one at a time, all in the
/// worktree's editor assistant conversation.
class EditorAssistRunner extends ChangeNotifier {
  EditorAssistRunner({
    required this.client,
    required this.workspaceId,
    required this.abandoned,
  });

  final ManagementAgentClient client;
  final String workspaceId;

  /// Whether the user has left the worktree.
  final bool Function() abandoned;

  /// For a conversation that has to be made, in the language of the app.
  String title = '';

  final waiting = <EditorAssistRequest>[];
  EditorAssistRequest? current;
  bool needsApproval = false;

  /// What the Agent waits to be allowed, and the turn that asks.
  List<ManagementJson> permissions = const [];
  ManagementScope? askingScope;
  String? askingTurn;
  final _answered = <String>{};

  /// What the Host allowed by itself for the latest request.
  List<ManagementJson> allowedUnasked = const [];

  /// The changes of a proposal that still wait, by its edit ID, so a box
  /// that is opened again goes on where it was.
  final reviews = <String, ManagementEditReview>{};

  /// Words typed but not sent, per tab.
  final drafts = <String, String>{};

  String? sessionId;
  String? reply;

  /// The tab that [reply] answers.
  String? replyTabId;

  /// An English source string of the app, or what the Host said.
  String? error;

  /// A configured model that the conversation does not offer.
  String? missingModel;

  /// The models the conversation offers, once it has started.
  List<({String value, String name})> models = const [];
  String? model;

  /// Changes that were discarded, which a box does not show again.
  final discarded = <String>{};

  /// The option and model to give back after a request that borrowed it.
  (String, String)? _borrowed;
  ManagementScope? _scope;
  String? _turn;
  int _run = 0;
  bool _disposed = false;

  bool get busy => current != null;

  void ask(EditorAssistRequest request) {
    waiting.add(request);
    _changed();
    unawaited(_next());
  }

  void cancelWaiting(int index) {
    waiting.removeAt(index);
    _changed();
  }

  /// Stops the running request and goes on with the next one.
  Future<void> cancelCurrent() async {
    await _stop();
    // The next turn may run for long, and stopping is done now.
    unawaited(_next());
  }

  /// A tab that was closed takes its requests with it.
  void cancelTab(String tabId) {
    waiting.removeWhere((request) => request.tabId == tabId);
    if (current?.tabId == tabId) {
      unawaited(cancelCurrent());
    } else {
      _changed();
    }
  }

  Future<void> cancelAll() {
    waiting.clear();
    return _stop();
  }

  /// Ends only the turn that a request of the box started.
  Future<void> _stop() async {
    final (scope, turn) = (_scope, _turn);
    _run++;
    _turn = null;
    current = null;
    _forgetQuestions();
    _changed();
    if (scope == null || turn == null) return;
    try {
      await client.cancel(scope, turn);
      await _giveBack(scope);
    } catch (failure) {
      // What waits goes on, after the turn that could not be stopped.
      error = '$failure';
      _changed();
    }
  }

  Future<void> _giveBack(ManagementScope scope) async {
    final borrowed = _borrowed;
    if (borrowed == null) return;
    try {
      await client.setConfigOption(scope, borrowed.$1, borrowed.$2);
      _borrowed = null;
      model = borrowed.$2;
    } catch (_) {
      // Refused while a turn runs. The next request gives it back.
    }
  }

  /// The next request begins a conversation without the old one.
  Future<void> startOver() async {
    await cancelAll();
    error = null;
    try {
      final record = (await _find()).record;
      if (record != null) {
        await client.updateSession(
          id: record['id'] as String,
          revision: record['revision'] as int,
          title: record['title'] as String,
          pinned: record['pinned'] == true,
          archived: true,
        );
      }
      sessionId = reply = replyTabId = missingModel = model = null;
      models = const [];
    } catch (failure) {
      error = '$failure';
    }
    _changed();
  }

  Future<void> _next() async {
    if (busy || waiting.isEmpty) return;
    final request = current = waiting.removeAt(0);
    final run = ++_run;
    reply = error = missingModel = null;
    allowedUnasked = const [];
    _changed();
    try {
      final answer = await _send(request, run);
      if (run != _run) return;
      reply = answer;
      replyTabId = request.tabId;
    } catch (failure) {
      if (run != _run) return;
      if (failure is _MissingManagementAgent) request.restoreDraft?.call();
      error = failure is StateError ? failure.message : '$failure';
    }
    current = null;
    _forgetQuestions();
    _turn = null;
    _changed();
    await _next();
  }

  void _forgetQuestions() {
    needsApproval = false;
    permissions = const [];
    askingScope = askingTurn = null;
    _answered.clear();
  }

  /// Whether the answer to [key] is on its way.
  bool answering(String key) => _answered.contains(key);

  /// Sends the choice of the user, once. A question that was answered in the
  /// chat in the meantime is refused by the Host and gone at the next look.
  Future<void> answer(
    ManagementScope scope,
    String turn,
    String key,
    String? option,
  ) async {
    if (!_answered.add(key)) return;
    _changed();
    try {
      await client.permission(scope, turn, key, option);
    } catch (_) {
      // Still there at the next look means it can be pressed again.
      _answered.remove(key);
      _changed();
    }
  }

  void _look(String id, ManagementJson live) {
    final asks = managementItems(live['permissions']);
    final done = managementItems(live['allowedUnasked']);
    final waits = asks.any((one) => one['submitted'] != true);
    final same =
        waits == needsApproval &&
        jsonEncode(asks) == jsonEncode(permissions) &&
        (done.isEmpty || jsonEncode(done) == jsonEncode(allowedUnasked));
    if (same) return;
    needsApproval = waits;
    permissions = asks;
    if (done.isNotEmpty) allowedUnasked = done;
    final (generation, turn) = (live['generation'], live['turnId']);
    askingScope = generation is String ? ManagementScope(id, generation) : null;
    askingTurn = turn is String ? turn : null;
    _changed();
  }

  /// The first conversation of this worktree that is not archived. The ids
  /// follow from the worktree, so both desktop apps find the same one without
  /// the Host knowing what it is for.
  Future<({String id, ManagementJson? record})> _find() async {
    final all = {
      for (final item in await client.sessions(includeArchived: true))
        managementJson(item['record'])['id']: managementJson(item['record']),
    };
    for (var n = 0; n < 1000; n++) {
      final id = const Uuid().v5(
        Namespace.url.value,
        'alera:editor-assistant:$workspaceId:$n',
      );
      final record = all[id];
      if (record?['archived'] != true) return (id: id, record: record);
    }
    throw StateError('Too many archived editor assistant conversations.');
  }

  /// The configured Agent, when the management Agents have it.
  Future<String?> _available(String? wanted) async {
    if (wanted == null) return null;
    final rows = await client.providers();
    return rows.any(
          (row) => row['provider'] == wanted && row['available'] == true,
        )
        ? wanted
        : null;
  }

  /// Polls without any more of the turn being saved, about 16 seconds.
  static const _saveStallPolls = 40;

  Future<String> _send(EditorAssistRequest request, int run) async {
    void check() {
      if (run != _run) throw StateError('Cancelled');
    }

    final wanted = await _available(request.choice.provider);
    final found = await _find();
    check();
    final id = found.id;
    var record = found.record;
    if (record == null) {
      final answer = await client.preferences();
      final preferences = answer['preferences'] is Map
          ? managementJson(answer['preferences'])
          : answer;
      final provider = wanted ?? preferences['defaultProvider'] as String?;
      if (provider == null) throw _MissingManagementAgent();
      check();
      await client.createSession(
        id: id,
        provider: provider,
        title: title,
        mcpEnabled: preferences['mcpEnabled'] != false,
      );
    }
    check();
    sessionId = id;
    try {
      await client.editorAssistant(id: id);
    } catch (_) {
      // An older Host asks for each request.
    }
    check();
    // A turn that was started in the chat comes first.
    var status = await _wait(id, run, const {
      'starting',
      'stopping',
      'queued',
      'running',
      'cancelling',
    });
    if (record != null && wanted != null && record['provider'] != wanted) {
      // The history stays, and nothing is lost when the change fails.
      record = managementJson((await client.status(id))['record']);
      check();
      await client.switchAgent(
        id: id,
        revision: record['revision'] as int,
        provider: wanted,
      );
      status = await _wait(id, run, const {'stopping'});
    }
    if (status['phase'] != 'ready') {
      await client.start(id);
      status = await _wait(id, run, const {
        'starting',
        'stopping',
        'queued',
        'running',
      });
    }
    final generation = status['generation'] as String?;
    if (status['phase'] != 'ready' || generation == null) {
      throw StateError('Management Agent did not become ready');
    }
    final scope = ManagementScope(id, generation);
    await _choose(scope, status, request.choice);
    check();
    final key = '$id:$generation';
    final text = request.compose(key);
    try {
      final sent = await client.prompt(scope, text);
      final turn = sent['turnId'] as String?;
      if (run != _run) {
        // Cancelled while it was on its way.
        if (turn != null) await client.cancel(scope, turn);
        check();
      }
      _scope = scope;
      _turn = turn;
    } catch (_) {
      request.forget(key);
      rethrow;
    }
    final ended = await _wait(id, run, const {
      'queued',
      'running',
      'cancelling',
    });
    // Nothing is left to stop, and saving the answer may take a moment.
    _turn = null;
    await _giveBack(scope);
    await _waitUntilSaved(id, run, ended);
    return _answer(id, run, text);
  }

  /// The Host saves a turn shortly after it ended, and refuses to be asked to
  /// while the conversation lives. [ended] is the status that showed the end,
  /// so its latest event is the last one of the answer.
  Future<void> _waitUntilSaved(String id, int run, ManagementJson ended) async {
    final latest = ended['latestCursor'] as int? ?? 0;
    var live = ended;
    var best = 0;
    var stalled = 0;
    while (true) {
      final saved = live['historySavedThroughCursor'] as int? ?? 0;
      // A new run only starts after the earlier one was saved.
      if (saved >= latest || live['generation'] != ended['generation']) return;
      if (saved > best) {
        best = saved;
        stalled = 0;
      } else if (stalled >= _saveStallPolls) {
        throw StateError('Some live history has not been saved.');
      }
      stalled++;
      await Future<void>.delayed(const Duration(milliseconds: 400));
      live = managementJson((await client.status(id))['live']);
      if (run != _run) throw StateError('Cancelled');
    }
  }

  /// The saved answer to [text], reading back until the request is found.
  Future<String> _answer(String id, int run, String text) async {
    final cache = ManagementSessionCache(id);
    int? before;
    while (true) {
      cache.appendTail(
        await client.history(id, before: before, limit: 128),
        before: before,
      );
      if (run != _run) throw StateError('Cancelled');
      final messages = cache.messages;
      before = cache.beforeSequence;
      if (_askedAt(text, messages) >= 0 || !cache.hasOlder || before == null) {
        return _answerTo(text, messages);
      }
    }
  }

  /// Where the message of this request is.
  int _askedAt(String text, List<ManagementMessage> messages) {
    final tag = RegExp(r'alera-edit:[A-Za-z0-9-]+').stringMatch(text);
    return messages.lastIndexWhere((message) {
      if (message.kind != 'user') return false;
      // The words of a message are set apart from its editor context, which
      // holds the tag.
      final sent = message.sent ?? message.text;
      return tag == null ? sent == text : sent.contains(tag);
    });
  }

  /// What the Agent said to [text], not to what was typed in the chat after it.
  String _answerTo(String text, List<ManagementMessage> messages) {
    final from = _askedAt(text, messages);
    // The request may be further back than what was read.
    if (from < 0 && messages.any((message) => message.kind == 'user')) {
      return '';
    }
    final answer = <String>[];
    for (final message in messages.skip(from + 1)) {
      if (message.kind == 'user') break;
      if (message.kind == 'assistant') answer.add(message.text);
    }
    return answer.join('\n\n');
  }

  Future<ManagementJson> _wait(String id, int run, Set<String> during) async {
    while (true) {
      final live = managementJson((await client.status(id))['live']);
      if (abandoned()) unawaited(cancelAll());
      if (run != _run) throw StateError('Cancelled');
      _look(id, live);
      if (!during.contains(live['phase'])) return live;
      await Future<void>.delayed(const Duration(milliseconds: 400));
    }
  }

  Future<void> _choose(
    ManagementScope scope,
    ManagementJson status,
    EditorAssistChoice choice,
  ) async {
    for (final option in managementItems(status['configOptions'])) {
      final isModel = option['category'] == 'model' || option['id'] == 'model';
      final isEffort = option['category'] == 'thought_level';
      if (!isModel && !isEffort) continue;
      final offered = [
        for (final one in managementItems(option['options']))
          (value: '${one['value']}', name: '${one['name']}'),
      ];
      var current = '${option['currentValue']}';
      var wanted = isModel ? choice.model : choice.thinking;
      // A model that was borrowed and could not be given back yet.
      if (isModel && _borrowed != null) {
        wanted ??= _borrowed!.$2;
        if (!choice.once) _borrowed = null;
      }
      if (wanted != null && wanted != current) {
        if (offered.any((one) => one.value == wanted)) {
          if (isModel && choice.once) {
            _borrowed ??= ('${option['id']}', current);
          }
          await client.setConfigOption(scope, '${option['id']}', wanted);
          current = wanted;
        } else if (isModel) {
          missingModel = wanted;
        }
      }
      if (isModel) {
        models = offered;
        model = current;
      }
    }
    _changed();
  }

  void _changed() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}
