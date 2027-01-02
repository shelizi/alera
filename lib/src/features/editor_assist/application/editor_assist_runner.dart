import 'dart:async';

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
    required this.editId,
    this.file,
    this.restoreDraft,
    this.composeWhole,
  });

  final String tabId;
  final String words;
  final EditorAssistChoice choice;

  /// Adds what the editor showed when the request was made. The argument is
  /// the key under which the receiver keeps what it gets.
  final String Function(String key) compose;

  /// [compose] with the whole file, for an Agent that cannot read it itself.
  final String Function(String key)? composeWhole;
  final void Function(String key) forget;

  /// The text of the file when the request was made, and under which edit ID
  /// [compose] kept it.
  final String? file;
  final String? Function() editId;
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

  /// The changes of a proposal that still wait, by its edit ID, so a box
  /// that is opened again goes on where it was.
  final reviews = <String, ManagementEditReview>{};

  /// Words typed but not sent, per tab.
  final drafts = <String, String>{};

  String? sessionId;
  String? reply;

  /// The change the latest request ended with, and its edit ID.
  ManagementEditProposal? proposal;
  String? proposalId;

  /// The tab that [reply] answers.
  String? replyTabId;

  /// An English source string of the app, or what the Host said.
  String? error;

  /// A configured model that the conversation does not offer.
  String? missingModel;

  /// The models the conversation offers, once it has started.
  List<({String value, String name, bool free})> models = const [];
  String? model;

  /// Changes that were discarded, which a box does not show again.
  final discarded = <String>{};

  /// The option and model to give back after a request that borrowed it.
  (String, String)? _borrowed;
  ManagementScope? _scope;
  String? _turn;
  int _run = 0;

  /// The conversation being opened before anything was asked.
  Future<void>? _warming;

  /// The user went on in the chat, so only a request takes it back.
  bool _released = false;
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

  /// Gives the conversation its usual tools back, to go on in the chat.
  Future<bool> releaseToChat() async {
    final id = sessionId;
    if (id == null || busy) return false;
    try {
      await client.editorAssistant(id, release: true);
      _released = true;
      return true;
    } catch (failure) {
      error = '$failure';
      _changed();
      return false;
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
      proposal = proposalId = null;
      models = const [];
    } catch (failure) {
      error = '$failure';
    }
    _changed();
  }

  /// Opens the conversation when the box opens, so the first answer does not
  /// wait for it. Nothing is asked, and a failure is told by the request.
  void warm(EditorAssistChoice choice, String? file) {
    if (busy || waiting.isNotEmpty || _warming != null || _released) return;
    final run = _run;
    _warming = _open(choice, file, run)
        .then<void>((_) {})
        .catchError((Object _) {})
        .whenComplete(() {
          _warming = null;
          _changed();
        });
  }

  Future<void> _next() async {
    if (busy || waiting.isEmpty) return;
    final request = current = waiting.removeAt(0);
    _released = false;
    reply = error = missingModel = null;
    proposal = proposalId = null;
    _changed();
    await _warming;
    // Stopped while the conversation was still opening.
    if (!identical(current, request)) return;
    final run = ++_run;
    try {
      final answer = await _send(request, run);
      if (run != _run) return;
      reply = answer.reply;
      proposal = answer.proposal;
      proposalId = answer.proposal == null ? null : request.editId();
      replyTabId = request.tabId;
      error = answer.problem;
    } catch (failure) {
      if (run != _run) return;
      if (failure is _MissingManagementAgent) request.restoreDraft?.call();
      error = failure is StateError ? failure.message : '$failure';
    }
    current = null;
    _turn = null;
    _changed();
    await _next();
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

  /// Gets the editor assistant conversation ready to be asked.
  Future<({String id, ManagementJson status, bool devin})> _open(
    EditorAssistChoice choice,
    String? file,
    int run,
  ) async {
    void check() {
      if (run != _run) throw StateError('Cancelled');
    }

    final wanted = await _available(choice.provider);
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
        // Its only way to propose a change.
        mcpEnabled: true,
      );
    }
    check();
    sessionId = id;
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
    final devin = (wanted ?? record?['provider']) == 'devin';
    // Refused by a Host or an Agent that cannot limit it, and then nothing is
    // asked. It also stops a program that was started with more.
    final limited = await client.editorAssistant(
      id,
      workspaceId: workspaceId,
      file: file,
      // Devin takes its model when its program starts. A model configured for
      // another Agent is not one of its own.
      model: devin && (choice.provider == 'devin' || choice.once)
          ? choice.model
          : null,
    );
    // The Host knows which Agent it is when the configured one is not used.
    final isDevin = limited['model'] is String;
    if (isDevin) {
      models = [
        for (final one in managementItems(limited['models']))
          (
            value: '${one['value']}',
            name: '${one['name']}',
            free: one['free'] == true,
          ),
      ];
      model = limited['model'] as String;
    }
    status = await _wait(id, run, const {'stopping'});
    check();
    if (status['phase'] != 'ready') {
      await client.start(id);
      status = await _wait(id, run, const {
        'starting',
        'stopping',
        'queued',
        'running',
      });
    }
    if (status['phase'] != 'ready' || status['generation'] is! String) {
      throw StateError(
        status['error'] as String? ?? 'Management Agent did not become ready',
      );
    }
    return (id: id, status: status, devin: isDevin);
  }

  Future<({String reply, ManagementEditProposal? proposal, String? problem})>
  _send(EditorAssistRequest request, int run) async {
    void check() {
      if (run != _run) throw StateError('Cancelled');
    }

    final opened = await _open(request.choice, request.file, run);
    final (id, status) = (opened.id, opened.status);
    final generation = status['generation'] as String;
    final scope = ManagementScope(id, generation);
    await _choose(scope, status, request.choice);
    check();
    final key = '$id:$generation';
    final compose = opened.devin ? request.composeWhole : null;
    final text = (compose ?? request.compose)(key);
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
    // The Host stops a Devin that left Ask mode, and that has to be told.
    if (opened.devin && ended['phase'] == 'failed') {
      throw StateError(
        ended['error'] as String? ?? 'Management agent stopped unexpectedly',
      );
    }
    await _waitUntilSaved(id, run, ended);
    return (
      reply: await _answer(id, run, text),
      proposal: ManagementEditProposal.from(ended['editorProposal']),
      problem: ended['editorProblem'] as String?,
    );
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
          (value: '${one['value']}', name: '${one['name']}', free: false),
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
