import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_room_todos.dart';
import 'package:flutter_test/flutter_test.dart';

class _Client extends Fake implements ManagementAgentClient {
  final deleted = <String>[];
  bool fail = false;

  @override
  Future<List<ManagementLeadTodo>> deleteLeadTodo(
    String id, {
    String? botId,
  }) async {
    if (fail) throw StateError('offline');
    deleted.add(id);
    return const [];
  }
}

void main() {
  test('sends a delete at once when the list goes out of sight', () async {
    final client = _Client()..fail = true;
    final todos = ManagementRoomTodos(
      client: () => client,
      act: (action, failure, {reasons = false}) async {
        try {
          await action();
          return true;
        } catch (_) {
          return false;
        }
      },
      refresh: () {},
      changed: () {},
    );
    final item = ManagementLeadTodo.fromJson({'id': 'a', 'title': 'A'})!;

    todos.delete('a');
    todos.sendWaiting();
    await Future<void>.delayed(Duration.zero);
    expect(todos.deleting('a'), isFalse);
    // It did not go, so it stays in the list.
    expect(todos.shown([item]), [item]);

    client.fail = false;
    todos.delete('a');
    todos.sendWaiting();
    await Future<void>.delayed(Duration.zero);
    expect(client.deleted, ['a']);
    expect(todos.shown([item]), isEmpty);
  });
}
