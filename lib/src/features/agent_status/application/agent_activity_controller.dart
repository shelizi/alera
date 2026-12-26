import 'dart:async';

import 'package:alera/src/features/agent_status/domain/agent_activity.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:logging/logging.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'agent_activity_controller.g.dart';

const String _coalesceKey = 'agentActivity';
final _log = Logger('AleraAgentActivity');

typedef AgentActivityRequest = Future<Object?> Function(
  String type,
  Map<String, Object?> payload,
);

/// Finished turns by tab, or null while the Host does not keep them. Nothing
/// here talks to a Host until [agentActivitySync] has found one that does.
@Riverpod(keepAlive: true)
class AgentActivityController extends _$AgentActivityController {
  AgentActivityRequest? _request;
  var _stored = <String, AgentActivityEntry>{};

  /// Shown at once, and kept over a list that was read before the Host knew.
  final _pending =
      <({AgentActivityMark mark, List<AgentActivityTurn> turns})>[];

  @override
  Map<String, AgentActivityEntry>? build() => null;

  void replace(List<AgentActivityEntry> entries, AgentActivityRequest request) {
    _request = request;
    _stored = {for (final entry in entries) entry.tabId: entry};
    _publish();
  }

  void unsupported() {
    _request = null;
    _stored = {};
    if (state != null) state = null;
  }

  void _publish() {
    final next = Map.of(_stored);
    for (final (:mark, :turns) in _pending) {
      _apply(next, mark, turns);
    }
    state = Map.unmodifiable(next);
  }

  static void _apply(
    Map<String, AgentActivityEntry> entries,
    AgentActivityMark mark,
    List<AgentActivityTurn> turns,
  ) {
    for (final turn in turns) {
      final entry = entries[turn.tabId];
      if (entry != null) {
        entries[turn.tabId] = entry.marked(mark, turn.finishedAt);
      }
    }
  }

  /// False when the Host did not confirm the change, which is then undone.
  Future<bool> mark(
    AgentActivityMark mark,
    List<AgentActivityTurn> turns,
  ) async {
    final request = _request;
    if (request == null) return false;
    if (turns.isEmpty) return true;
    final change = (mark: mark, turns: turns);
    _pending.add(change);
    _publish();
    var saved = false;
    try {
      await request(mark.method, {
        'items': [
          for (final turn in turns)
            {'tabId': turn.tabId, 'finishedAt': turn.finishedAt},
        ],
      });
      saved = true;
    } on Object catch (error) {
      _log.warning('Agent activity was not saved: ${error.runtimeType}');
    }
    if (!ref.mounted) return saved;
    _pending.removeWhere((other) => identical(other.turns, turns));
    // Another Host may have answered meanwhile.
    if (!identical(request, _request)) return saved;
    if (saved) _apply(_stored, mark, turns);
    _publish();
    return saved;
  }
}

@Riverpod(keepAlive: true)
void agentActivitySync(Ref ref) {
  final client = ref.watch(runtimeHostClientProvider);
  final coalescer = ref.watch(runtimeChangeCoalescerProvider);
  final owner = Object();
  var disposed = false;
  var generation = 0;
  Future<Object?> request(String type, Map<String, Object?> payload) =>
      client.runtimeRequest(type, payload);

  Future<void> refresh() async {
    final requested = ++generation;
    final controller = ref.read(agentActivityControllerProvider.notifier);
    try {
      final reply = await request('agentActivity.list', const {});
      if (disposed || requested != generation) return;
      if (reply is! Map || reply['items'] is! List) {
        controller.unsupported();
        return;
      }
      controller.replace(
        (reply['items'] as List)
            .map(AgentActivityEntry.decode)
            .nonNulls
            .toList(),
        request,
      );
    } on StateError {
      // An older Host does not know the request. Its Agents keep the read
      // state of this window alone.
      if (!disposed && requested == generation) controller.unsupported();
    } on Object catch (error) {
      // The connection failed. What is known stays until it is back.
      _log.fine('Agent activity was not read: ${error.runtimeType}');
    }
  }

  final subscription = client.runtimeEvents.listen((event) {
    if (event.name == 'agentActivityChanged') {
      coalescer.schedule(_coalesceKey, owner, refresh);
    } else if (event.name == aleraRuntimeHostConnectedEvent) {
      coalescer.cancel(_coalesceKey, owner);
      unawaited(refresh());
    }
  });
  ref.onDispose(() {
    disposed = true;
    coalescer.cancel(_coalesceKey, owner);
    unawaited(subscription.cancel());
  });
  unawaited(refresh());
}
