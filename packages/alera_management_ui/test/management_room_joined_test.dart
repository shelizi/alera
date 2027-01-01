import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

const _terminal = {
  'projectId': 'app',
  'workspaceId': 'main',
  'workspaceInstanceId': 'instance',
  'workspaceName': 'main',
  'tabId': 'build-tab',
  'title': 'Build',
};

Future<void> _write(WidgetTester tester, String text) async {
  await tester.enterText(input, text);
  await settle(tester);
  await tester.tap(find.byKey(const Key('management-room-send')));
  await settle(tester);
}

void main() {
  test('a joined message remembers what was joined into it', () {
    ManagementRoomOutgoing waiting(String id) => ManagementRoomOutgoing(
      id: id,
      text: id,
      projectId: 'app',
      sentAt: DateTime(2027),
    )..waiting = true;
    var next = 0;
    String id() => 'joined-${++next}';
    final once = managementMergeWaiting([waiting('a'), waiting('b')], id);
    final twice = managementMergeWaiting([once.single, waiting('c')], id);
    expect(twice.single.joined, ['joined-1', 'a', 'b', 'c']);
  });

  testWidgets('a Terminal asked for offline opens here after joining', (
    tester,
  ) async {
    final rooms = Rooms()..host.memory.selectedRoom = '';
    final opened = <ManagementAssignment>[];
    Widget panel({required bool connected}) => rooms.panel(
      connected: connected,
      openWorker: (item) async {
        opened.add(item);
        return true;
      },
    );
    await tester.pumpWidget(panel(connected: false));
    await settle(tester);
    await _write(tester, 'Open that Terminal');
    await _write(tester, 'Please');
    await tester.pumpWidget(panel(connected: true));
    await settle(tester);
    rooms.say(
      'Build · main',
      more: {
        'author': 'bot',
        'authorName': 'Scout',
        'replyTo': rooms.posted.single['messageId'],
        'opensTerminal': _terminal,
      },
    );
    rooms.changes.add(null);
    await settle(tester);
    expect(opened.single.tabId, 'build-tab');
    await close(tester);
  });

  test('a joined message that fails is told where it was written', () async {
    final rooms = Rooms();
    final controller = ManagementRoomsController(
      ManagementAgentClient(
        (method, payload, _) async =>
            rooms.host.answers[method.split('.').last]!(payload),
      ),
      rooms.changes.stream,
    )..open('');
    await pumpEventQueue();
    var lost = 0;
    controller.onLost = () => lost++;
    controller.hold(offline: true, forbidden: false);
    controller.post('first', project: 'app');
    controller.post('second', project: 'app');
    controller.hold(offline: false, forbidden: false);
    await pumpEventQueue();
    expect(lost, 0);
    // A new map: the page read before holds the old one.
    rooms.messages.last = {...rooms.messages.last, 'delivery': 'failed'};
    rooms.changes.add(null);
    await pumpEventQueue();
    expect(lost, 1);
    controller.dispose();
  });
}
