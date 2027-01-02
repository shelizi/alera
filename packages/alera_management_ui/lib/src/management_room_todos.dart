import 'package:alera_management/alera_management.dart';

import 'management_room_act.dart';

/// What the user does with the todo list of the lead.
class ManagementRoomTodos {
  ManagementRoomTodos({
    required this.client,
    required this.act,
    required this.refresh,
  });

  final ManagementAgentClient Function() client;
  final ManagementRoomAct act;
  final void Function() refresh;

  static const _failed = 'Could not update the todo list. Try again.';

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

  Future<bool> delete(String id) => act(() async {
    await client().deleteLeadTodo(id);
    refresh();
  }, _failed);
}
