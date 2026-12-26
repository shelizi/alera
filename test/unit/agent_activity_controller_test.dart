import 'dart:async';

import 'package:alera/src/features/agent_status/application/agent_activity_controller.dart';
import 'package:alera/src/features/agent_status/domain/agent_activity.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/workbench/application/workbench_tab_acknowledgements.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final finished = DateTime.utc(2026, 12, 26, 9, 0, 0, 0, 123);
  final at = finished.microsecondsSinceEpoch;
  AgentActivityEntry entry({int? finishedAt, int readAt = 0}) =>
      AgentActivityEntry(
        tabId: 'tab',
        sessionId: 'session',
        agentType: AgentType.claude,
        finishedAt: finishedAt ?? at,
        readAt: readAt,
      );
  final done = AgentStatusEntry(
    terminalSessionId: 'session',
    workspaceId: 'workspace',
    tabId: 'tab',
    agentType: AgentType.claude,
    state: AgentStatusState.done,
    prompt: '',
    updatedAt: finished,
    stateStartedAt: finished,
  );

  late ProviderContainer container;
  late List<(String, Map<String, Object?>)> sent;
  AgentActivityController controller() =>
      container.read(agentActivityControllerProvider.notifier);
  AgentActivityEntry? known() =>
      container.read(agentActivityControllerProvider)?['tab'];
  Map<String, DateTime> receipts() =>
      container.read(workbenchTabCompletionAcknowledgementsControllerProvider);
  WorkbenchTabCompletionAcknowledgementsController tabs() => container.read(
    workbenchTabCompletionAcknowledgementsControllerProvider.notifier,
  );
  Future<Object?> accept(String type, Map<String, Object?> payload) async {
    sent.add((type, payload));
    return {'changed': 1};
  }

  setUp(() {
    container = ProviderContainer();
    sent = [];
    addTearDown(container.dispose);
    container.listen(
      workbenchTabCompletionAcknowledgementsControllerProvider,
      (_, _) {},
    );
  });

  test(
    'viewing a tab tells the Host, which decides for every window',
    () async {
      controller().replace([entry()], accept);
      expect(isCompletionAcknowledged(receipts(), done), isFalse);

      tabs().acknowledge(done);
      expect(isCompletionAcknowledged(receipts(), done), isTrue);
      expect(known()!.unread, isFalse);
      expect(sent.single.$1, 'agentActivity.markRead');
      expect(sent.single.$2['items'], [
        {'tabId': 'tab', 'finishedAt': at},
      ]);
      await pumpEventQueue();

      // Another window marked it as unread, then a third one read it.
      controller().replace([entry(readAt: at - 1)], accept);
      expect(isCompletionAcknowledged(receipts(), done), isFalse);
      controller().replace([entry(readAt: at)], accept);
      expect(isCompletionAcknowledged(receipts(), done), isTrue);
      tabs().markUnread(done);
      expect(known()!.unread, isTrue);
      expect(sent.last.$1, 'agentActivity.markUnread');
    },
  );

  test('a list read before the change does not undo it', () async {
    final reply = Completer<Object?>();
    Future<Object?> host(String _, Map<String, Object?> _) => reply.future;
    controller().replace([entry()], host);
    final marked = controller().mark(AgentActivityMark.read, [
      (tabId: 'tab', finishedAt: at),
    ]);
    controller().replace([entry()], host);
    expect(known()!.unread, isFalse);
    reply.complete(null);
    expect(await marked, isTrue);
    expect(known()!.unread, isFalse);
  });

  test('a change the Host refused is taken back', () async {
    controller().replace([entry()], (_, _) async => throw StateError('no'));
    final marked = controller().mark(AgentActivityMark.clear, [
      (tabId: 'tab', finishedAt: at),
    ]);
    expect(known()!.cleared, isTrue);
    expect(await marked, isFalse);
    expect(known()!.cleared, isFalse);
  });

  test('a newer turn is unread, and a read one never hides it', () {
    controller().replace([entry(finishedAt: at + 5, readAt: at)], accept);
    expect(known()!.unread, isTrue);
    expect(known()!.marked(AgentActivityMark.read, at).unread, isTrue);
    expect(known()!.marked(AgentActivityMark.clear, at + 9).clearedAt, at + 5);
  });

  test('tabs that are still loading keep what the Host knows', () {
    controller().replace([entry(readAt: at)], accept);
    tabs().retainTerminalSessions({});
    expect(isCompletionAcknowledged(receipts(), done), isTrue);
  });

  test('without the Host the read state lasts as long as the window', () async {
    tabs().acknowledge(done);
    await pumpEventQueue();
    expect(isCompletionAcknowledged(receipts(), done), isTrue);
    expect(container.read(agentActivityControllerProvider), isNull);
    expect(sent, isEmpty);
  });
}
