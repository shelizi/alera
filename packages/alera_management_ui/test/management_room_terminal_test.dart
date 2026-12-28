import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/src/management_send_button.dart';
import 'package:flutter/services.dart';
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

void _show(Rooms rooms, String? replyTo) {
  rooms.say(
    'Build · main',
    more: {
      'author': 'bot',
      'authorName': 'Scout',
      'replyTo': replyTo,
      'opensTerminal': _terminal,
    },
  );
  rooms.changes.add(null);
}

void main() {
  for (final phone in [false, true]) {
    final where = phone ? 'phone' : 'computer';

    Future<(Rooms, List<ManagementAssignment>)> open(
      WidgetTester tester,
    ) async {
      final rooms = Rooms()..report('Ready');
      final opened = <ManagementAssignment>[];
      await tester.pumpWidget(
        rooms.panel(
          phone: phone,
          openWorker: (item) async {
            opened.add(item);
            return true;
          },
        ),
      );
      await settle(tester);
      await tester.tap(find.byKey(entrance));
      await settle(tester);
      return (rooms, opened);
    }

    Future<String> ask(WidgetTester tester, Rooms rooms) async {
      await tester.enterText(input, 'Open that Terminal');
      await settle(tester);
      if (phone) {
        await tester.tap(find.byType(ManagementSendButton));
      } else {
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      }
      await settle(tester);
      return rooms.posted.single['messageId'] as String;
    }

    testWidgets('a Terminal asked for on this $where opens here once', (
      tester,
    ) async {
      final (rooms, opened) = await open(tester);
      final id = await ask(tester, rooms);
      expect(opened, isEmpty);
      _show(rooms, id);
      await settle(tester);
      expect(opened.single.tabId, 'build-tab');
      expect(opened.single.workspaceId, 'main');
      rooms.changes.add(null);
      await settle(tester);
      expect(opened, hasLength(1));
      await close(tester);
    });

    testWidgets('a $where where something else is written keeps the button', (
      tester,
    ) async {
      final (rooms, opened) = await open(tester);
      final id = await ask(tester, rooms);
      await tester.enterText(input, 'And then');
      _show(rooms, id);
      await settle(tester);
      expect(opened, isEmpty);
      await tester.tap(find.text('Open Terminal'));
      await settle(tester);
      expect(opened.single.tabId, 'build-tab');
      await close(tester);
    });

    testWidgets('a $where where nobody asked shows only the button', (
      tester,
    ) async {
      final (rooms, opened) = await open(tester);
      _show(rooms, 'written-elsewhere');
      await settle(tester);
      expect(opened, isEmpty);
      expect(find.text('Open Terminal'), findsOneWidget);
      await close(tester);
    });
  }
}
