import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart';

import 'management_host_reason.dart';

/// The Agents that can be added to the group chat, and those that are in it.
/// It only asks the Host again while someone listens.
class ManagementRoomAgents extends ChangeNotifier {
  ManagementRoomAgents(this._client, Stream<Object?>? changes) {
    _changes = changes?.listen((_) => _changed());
  }

  ManagementAgentClient get client => _client;
  ManagementAgentClient _client;

  /// A phone gets a new one with every connection.
  set client(ManagementAgentClient value) {
    if (identical(value, _client)) return;
    _client = value;
    _changed();
  }

  late final StreamSubscription<Object?>? _changes;
  List<ManagementRoomAgent>? _items;
  ManagementAgentClient? _itemsFrom;
  final _changing = <String>{};
  String? _error;
  Timer? _soon;
  bool _loading = false;
  bool _again = false;
  bool _stale = true;
  bool _failed = false;
  bool _disposed = false;

  /// Null until they were read once.
  List<ManagementRoomAgent>? get items => _items;

  /// Whether they were read through [client].
  bool get current => identical(_itemsFrom, _client);

  /// Whether the last look failed, as with an older Host.
  bool get failed => _failed;
  String? get error => _error;
  bool isChanging(String tabId) => _changing.contains(tabId);
  ManagementRoomAgent? of(String? tabId) =>
      _items?.where((agent) => agent.tabId == tabId).firstOrNull;

  @override
  void addListener(VoidCallback listener) {
    super.addListener(listener);
    if (_stale) unawaited(load());
  }

  void _changed() {
    _stale = true;
    // Several Agents may change at once.
    if (hasListeners) {
      _soon ??= Timer(const Duration(milliseconds: 400), () {
        _soon = null;
        unawaited(load());
      });
    }
  }

  Future<void> load() async {
    if (_loading) {
      _again = true;
      return;
    }
    _loading = true;
    _stale = false;
    final client = _client;
    try {
      final items = await client.roomAgents();
      if (identical(client, _client)) {
        _items = items;
        _itemsFrom = client;
      }
      _failed = false;
    } catch (_) {
      // What was read before stays.
      _failed = true;
    }
    _loading = false;
    _notify();
    if (_again && !_disposed) {
      _again = false;
      await load();
    }
  }

  /// The Agent as it is in the chat then, or null when it could not be added.
  Future<ManagementRoomAgent?> follow(ManagementRoomAgent agent) async {
    final done = await _change(
      agent,
      () => client.followRoomAgent(
        workspaceId: agent.workspaceId,
        tabId: agent.tabId,
      ),
      'The Agent could not be added. It may be closed.',
    );
    final added = of(agent.tabId);
    return done && added?.assignmentId != null ? added : null;
  }

  Future<bool> unfollow(ManagementRoomAgent agent) async {
    final id = agent.assignmentId;
    return id != null &&
        await _change(
          agent,
          () => client.unfollowRoomAgent(id),
          'The Agent could not be taken out. Try again.',
        );
  }

  Future<bool> _change(
    ManagementRoomAgent agent,
    Future<List<ManagementRoomAgent>> Function() send,
    String failure,
  ) async {
    _error = null;
    _changing.add(agent.tabId);
    _notify();
    try {
      _items = await send();
      return true;
    } catch (error) {
      _error = managementHostReason(error) ?? failure;
      return false;
    } finally {
      _changing.remove(agent.tabId);
      _notify();
    }
  }

  void _notify() {
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _soon?.cancel();
    unawaited(_changes?.cancel());
    super.dispose();
  }
}
