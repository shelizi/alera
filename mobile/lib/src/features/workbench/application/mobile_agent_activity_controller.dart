import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_agent_activity.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_agent_activity_ledger.dart';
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
  final _ledger = MobileAgentActivityLedger();
  var _reading = 0;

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
      if (reading == _reading) _ledger.store(entries);
    } on Object catch (error, stackTrace) {
      _log.warning('Could not read Agent activity.', error, stackTrace);
      rethrow;
    }
    return _ledger.shown();
  }

  Future<void> refresh() async {
    final client = _client;
    if (client == null) return;
    final reading = ++_reading;
    try {
      final entries = await client.listAgentActivity();
      if (!ref.mounted || reading != _reading) return;
      _ledger.store(entries);
      state = AsyncData(_ledger.shown());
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
    _ledger.begin(mark, turns);
    state = AsyncData(_ledger.shown());
    var saved = false;
    try {
      await client.markAgentActivity(mark, turns);
      saved = true;
    } on Object catch (error, stackTrace) {
      _log.warning('Could not save Agent activity.', error, stackTrace);
    }
    if (!ref.mounted) return saved;
    _ledger.settle(mark, turns, saved: saved);
    state = AsyncData(_ledger.shown());
    // Replaces a list that was requested before the Host knew.
    unawaited(refresh());
    return saved;
  }
}
