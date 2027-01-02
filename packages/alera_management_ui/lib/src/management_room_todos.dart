import 'dart:async';

import 'package:alera_management/alera_management.dart';

import 'management_room_act.dart';

/// How long a deleted todo can still be brought back.
const managementTodoUndoTime = Duration(seconds: 6);

/// What the user does with the todo list of the lead.
///
/// A delete is only sent after [managementTodoUndoTime]. Until then the Host
/// keeps the item, so undoing gives back its words, place and what it waits
/// for without writing anything.
class ManagementRoomTodos {
  ManagementRoomTodos({
    required this.client,
    required this.act,
    required this.refresh,
    required this.changed,
  });

  final ManagementAgentClient Function() client;
  final ManagementRoomAct act;
  final void Function() refresh;
  final void Function() changed;

  static const _failed = 'Could not update the todo list. Try again.';

  /// The Host each waiting delete was pressed on, with its timer.
  final _waiting = <String, (ManagementAgentClient, Timer)>{};
  final _gone = <String>{};

  /// Whether the delete of [id] can still be undone.
  bool deleting(String id) => _waiting.containsKey(id);

  /// Without what was deleted and can no longer be brought back.
  List<ManagementLeadTodo> shown(List<ManagementLeadTodo> todos) =>
      _gone.isEmpty
      ? todos
      : [
          for (final todo in todos)
            if (!_gone.contains(todo.id)) todo,
        ];

  Future<bool> move(String id, int order) => act(() async {
    await client().saveLeadTodo(id: id, order: order);
    refresh();
  }, _failed);

  Future<bool> toggle(ManagementLeadTodo todo) => act(() async {
    final next = todo.status == ManagementLeadTodoStatus.completed
        ? ManagementLeadTodoStatus.pending
        : ManagementLeadTodoStatus.completed;
    await client().saveLeadTodo(id: todo.id, status: next);
    refresh();
  }, _failed);

  Future<bool> keepOpen(ManagementLeadTodo todo, bool enabled) => act(() async {
    await client().saveLeadTodo(id: todo.id, keepOpenOnAcceptance: enabled);
    refresh();
  }, _failed);

  void delete(String id) {
    if (_waiting.containsKey(id) || _gone.contains(id)) return;
    _waiting[id] = (client(), Timer(managementTodoUndoTime, () => _send(id)));
    changed();
  }

  void undo(String id) {
    final waiting = _waiting.remove(id);
    if (waiting == null) return;
    waiting.$2.cancel();
    changed();
  }

  Future<void> _send(String id) async {
    final waiting = _waiting.remove(id);
    if (waiting == null) return;
    _gone.add(id);
    final sent = await act(() async {
      await waiting.$1.deleteLeadTodo(id);
      refresh();
    }, _failed);
    // It is still there, so it shows again beside the reason.
    if (!sent) {
      _gone.remove(id);
      changed();
    }
  }

  /// Sends what can still be undone, once the list is out of sight. A delete
  /// that fails leaves the item in the list.
  void sendWaiting() {
    for (final id in _waiting.keys.toList()) {
      // This may be called while the page builds.
      scheduleMicrotask(() => unawaited(_send(id)));
    }
  }

  /// Leaving the chat does not bring back what the user deleted.
  void close() {
    for (final MapEntry(key: id, value: waiting) in _waiting.entries) {
      waiting.$2.cancel();
      // A delete that fails leaves the item to be seen at the next open.
      unawaited(
        waiting.$1.deleteLeadTodo(id).then((_) {}, onError: (Object _) {}),
      );
    }
    _waiting.clear();
  }
}
