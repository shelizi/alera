import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'agent_activity.g.dart';

/// Finished turns by tab, shared with the desktop and mobile apps. Null with a
/// Host that does not keep them.
@Riverpod(retry: neverRetry)
class AgentActivity extends _$AgentActivity {
  final _ledger = MobileAgentActivityLedger();
  MobileAgentActivityClient? _client;
  int _reading = 0;

  @override
  Future<Map<String, MobileAgentActivity>?> build(String runtimeId) async {
    final client = await ref.watch(hostConnectionProvider(runtimeId).future);
    if (!client.supportsAgentActivity || !ref.mounted) return null;
    _client = client;
    final events = client.events.listen((event) {
      if (event.name == 'agentActivityChanged') unawaited(refresh());
    });
    ref.onDispose(() => unawaited(events.cancel()));
    final reading = ++_reading;
    final entries = await client.listAgentActivity();
    if (reading == _reading) _ledger.store(entries);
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
    } on Object {
      // What is known stays until the connection is back.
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
    } on Object {
      // Reported by the result.
    }
    if (!ref.mounted) return saved;
    _ledger.settle(mark, turns, saved: saved);
    state = AsyncData(_ledger.shown());
    unawaited(refresh());
    return saved;
  }
}

/// Every Agent of the Host: open questions, running Agents, then finished work.
@riverpod
List<MobileAgentFeedRow> agentFeed(Ref ref, String runtimeId) {
  final catalog = ref.watch(hostCatalogProvider(runtimeId)).value;
  if (catalog == null) return const [];
  return projectMobileAgentFeed(
    workspaces: catalog.workspaces,
    projects: catalog.projects,
    presence: catalog.agents,
    activity: ref.watch(agentActivityProvider(runtimeId)).value ?? const {},
  );
}

/// How many Agents wait for the user or have a result nobody has seen.
@riverpod
int agentAttentionCount(Ref ref, String runtimeId) => ref
    .watch(agentFeedProvider(runtimeId))
    .where((row) => row.wantsAttention)
    .length;
