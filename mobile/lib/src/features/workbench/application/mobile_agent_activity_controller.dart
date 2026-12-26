import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_activity.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:logging/logging.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'mobile_agent_activity_controller.g.dart';

/// Finished turns by tab, or null with a Host that does not keep them for
/// phones.
@riverpod
class MobileAgentActivityController extends _$MobileAgentActivityController {
  static final _log = Logger('MobileAgentActivity');

  MobileAgentActivityClient? _client;
  var _stored = <String, MobileAgentActivity>{};
  var _reading = 0;

  /// Shown at once, and kept over a list that was read before the Host knew.
  final _pending =
      <({MobileAgentActivityMark mark, List<MobileAgentTurn> turns})>[];

  @override
  Future<Map<String, MobileAgentActivity>?> build(String hostId) async {
    final Object client = await ref.watch(
      workspaceClientProvider(hostId).future,
    );
    if (client is! MobileAgentActivityClient || !client.supportsAgentActivity) {
      return null;
    }
    _client = client;
    final subscription = client.events.listen((event) {
      if (event.name == 'agentActivityChanged') unawaited(refresh());
    });
    ref.onDispose(subscription.cancel);
    final reading = ++_reading;
    try {
      final entries = await client.listAgentActivity();
      if (reading == _reading) _store(entries);
    } on Object catch (error, stackTrace) {
      _log.warning('Could not read Agent activity.', error, stackTrace);
      rethrow;
    }
    return _shown();
  }

  void _store(List<MobileAgentActivity> entries) =>
      _stored = {for (final entry in entries) entry.tabId: entry};

  Map<String, MobileAgentActivity> _shown() {
    final next = Map.of(_stored);
    for (final (:mark, :turns) in _pending) {
      _apply(next, mark, turns);
    }
    return Map.unmodifiable(next);
  }

  static void _apply(
    Map<String, MobileAgentActivity> entries,
    MobileAgentActivityMark mark,
    List<MobileAgentTurn> turns,
  ) {
    for (final turn in turns) {
      final entry = entries[turn.tabId];
      if (entry != null) {
        entries[turn.tabId] = entry.marked(mark, turn.finishedAt);
      }
    }
  }

  Future<void> refresh() async {
    final client = _client;
    if (client == null) return;
    final reading = ++_reading;
    try {
      final entries = await client.listAgentActivity();
      if (!ref.mounted || reading != _reading) return;
      _store(entries);
      state = AsyncData(_shown());
    } on Object catch (error, stackTrace) {
      // What is known stays until the connection is back.
      _log.warning('Could not read Agent activity.', error, stackTrace);
    }
  }

  /// False when the Host did not confirm the change, which is then undone.
  Future<bool> mark(
    MobileAgentActivityMark mark,
    List<MobileAgentTurn> turns,
  ) async {
    final client = _client;
    if (client == null) return false;
    if (turns.isEmpty) return true;
    final change = (mark: mark, turns: turns);
    _pending.add(change);
    state = AsyncData(_shown());
    var saved = false;
    try {
      await client.markAgentActivity(mark, turns);
      saved = true;
    } on Object catch (error, stackTrace) {
      _log.warning('Could not save Agent activity.', error, stackTrace);
    }
    if (!ref.mounted) return saved;
    _pending.removeWhere((other) => identical(other.turns, turns));
    if (saved) _apply(_stored, mark, turns);
    state = AsyncData(_shown());
    // Replaces a list that was requested before the Host knew.
    unawaited(refresh());
    return saved;
  }
}
