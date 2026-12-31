import 'dart:async';

import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:flutter/foundation.dart';
import 'package:uuid/uuid.dart';

/// Which Agent, model and thinking level a request should use.
typedef EditorAssistChoice = ({
  String? provider,
  String? model,
  String? thinking,
});

class EditorAssistRequest {
  EditorAssistRequest({
    required this.words,
    required this.choice,
    required this.compose,
    required this.forget,
  });

  final String words;
  final EditorAssistChoice choice;

  /// Adds what the editor showed when the request was made.
  final String Function(String conversation) compose;
  final void Function(String conversation) forget;
}

/// The requests of the prompt box of one worktree, one at a time, all in the
/// worktree's editor assistant conversation.
class EditorAssistRunner extends ChangeNotifier {
  EditorAssistRunner({
    required this.client,
    required this.workspaceId,
    required this.title,
  });

  final ManagementAgentClient client;
  final String workspaceId;
  final String title;

  final waiting = <EditorAssistRequest>[];
  bool busy = false;
  bool needsApproval = false;
  String? sessionId;
  String? reply;
  String? error;

  /// The models the conversation offers, once it has started.
  List<({String value, String name})> models = const [];
  String? model;

  ManagementScope? _scope;
  String? _turn;
  int _run = 0;
  bool _disposed = false;

  void ask(EditorAssistRequest request) {
    waiting.add(request);
    _changed();
    unawaited(_next());
  }

  void cancelWaiting(int index) {
    waiting.removeAt(index);
    _changed();
  }

  Future<void> cancel() async {
    _run++;
    waiting.clear();
    busy = false;
    needsApproval = false;
    _changed();
    final (scope, turn) = (_scope, _turn);
    if (scope != null && turn != null) await client.cancel(scope, turn);
  }

  Future<void> _next() async {
    if (busy || waiting.isEmpty) return;
    final request = waiting.removeAt(0);
    final run = ++_run;
    busy = true;
    reply = null;
    error = null;
    _changed();
    try {
      final answer = await _send(request, run);
      if (run != _run) return;
      reply = answer;
    } catch (failure) {
      if (run != _run) return;
      error = '$failure';
    }
    busy = false;
    needsApproval = false;
    _turn = null;
    _changed();
    await _next();
  }

  /// The first conversation of this worktree that is not archived, made when
  /// there is none. The ids follow from the worktree, so both desktop apps
  /// find the same one without the Host knowing what it is for.
  Future<String> _conversation(String? wanted) async {
    final all = {
      for (final item in await client.sessions(includeArchived: true))
        managementJson(item['record'])['id']: managementJson(item['record']),
    };
    for (var n = 0; n < 1000; n++) {
      final id = const Uuid().v5(
        Namespace.url.value,
        'alera:editor-assistant:$workspaceId:$n',
      );
      final known = all[id];
      if (known != null && known['archived'] == true) continue;
      if (known != null && (wanted == null || known['provider'] == wanted)) {
        return id;
      }
      if (known != null) {
        // Another Agent was chosen, which needs a conversation of its own.
        await client.updateSession(
          id: id,
          revision: known['revision'] as int,
          title: known['title'] as String,
          pinned: known['pinned'] == true,
          archived: true,
        );
        continue;
      }
      final answer = await client.preferences();
      final preferences = answer['preferences'] is Map
          ? managementJson(answer['preferences'])
          : answer;
      final provider = wanted ?? preferences['defaultProvider'] as String?;
      if (provider == null) throw StateError('Choose a management Agent.');
      await client.createSession(
        id: id,
        provider: provider,
        title: title,
        mcpEnabled: preferences['mcpEnabled'] != false,
      );
      return id;
    }
    throw StateError('Too many archived editor assistant conversations.');
  }

  Future<String> _send(EditorAssistRequest request, int run) async {
    final id = sessionId = await _conversation(request.choice.provider);
    var status = await _wait(id, run, const {'starting', 'stopping'});
    if (!const {'ready', 'queued', 'running'}.contains(status['phase'])) {
      await client.start(id);
      status = await _wait(id, run, const {'starting', 'stopping'});
    }
    // A turn that was started in the chat comes first.
    status = await _wait(id, run, const {'queued', 'running', 'cancelling'});
    final generation = status['generation'] as String?;
    if (status['phase'] != 'ready' || generation == null) {
      throw StateError('Management Agent did not become ready');
    }
    final scope = _scope = ManagementScope(id, generation);
    await _choose(scope, status, request.choice);
    final text = request.compose(id);
    try {
      final sent = await client.prompt(scope, text);
      _turn = sent['turnId'] as String?;
    } catch (_) {
      request.forget(id);
      rethrow;
    }
    status = await _wait(id, run, const {'queued', 'running', 'cancelling'});
    await client.flushHistory(id);
    final messages = (ManagementSessionCache(
      id,
    )..appendTail(await client.history(id))).messages;
    final from = messages.lastIndexWhere((message) => message.kind == 'user');
    return [
      for (final message in messages.skip(from + 1))
        if (message.kind == 'assistant') message.text,
    ].join('\n\n');
  }

  Future<ManagementJson> _wait(String id, int run, Set<String> during) async {
    while (true) {
      final live = managementJson((await client.status(id))['live']);
      if (run != _run) throw StateError('Cancelled');
      _turn = live['turnId'] as String? ?? _turn;
      final asks = (live['permissions'] as List?)?.isNotEmpty == true;
      if (asks != needsApproval) {
        needsApproval = asks;
        _changed();
      }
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
      final wanted = isModel ? choice.model : choice.thinking;
      if (wanted != null &&
          wanted != current &&
          offered.any((one) => one.value == wanted)) {
        await client.setConfigOption(scope, '${option['id']}', wanted);
        current = wanted;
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
