import 'dart:math' as math;

import 'package:alera_management_ui/src/management_colors.dart';
import 'package:alera_management_ui/src/management_markdown.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_chat_features_test.dart' show update;
import 'management_chat_flow_test.dart' show Host, chat, wait;
import 'management_rooms_test.dart' show Rooms, close, settle;

const source = '''
# Result

The build is **fixed** now.
It took a while.

- one item
- another item
  1. inside

| Name | State |
| --- | --- |
| app | done |

```dart
void main() {
  print('a line that is much longer than the view is wide, so it scrolls');
}
```

The end.''';

final copied = <String>[];

Future<void> open(WidgetTester tester, {ScrollController? scroll}) async {
  copied.clear();
  tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
    SystemChannels.platform,
    (call) async {
      if (call.method == 'Clipboard.setData') {
        copied.add((call.arguments as Map)['text'] as String);
      }
      return null;
    },
  );
  addTearDown(
    () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      null,
    ),
  );
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: 380,
            child: ListView(
              controller: scroll,
              children: const [
                ManagementMarkdown(source: source),
                SizedBox(height: 20),
                ManagementMarkdown(source: 'Another message'),
                SizedBox(height: 600),
              ],
            ),
          ),
        ),
      ),
    ),
  );
}

Finder words(String text) => find.textContaining(text, findRichText: true).last;

Future<void> drag(WidgetTester tester, Offset from, Offset to) async {
  final mouse = await tester.startGesture(from, kind: PointerDeviceKind.mouse);
  await tester.pump();
  for (var step = 1; step <= 5; step++) {
    await mouse.moveTo(Offset.lerp(from, to, step / 5)!);
    await tester.pump();
  }
  await mouse.up();
  await tester.pump(const Duration(milliseconds: 400));
}

Future<void> copy(WidgetTester tester) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyC);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
  await tester.pump();
}

void main() {
  const desktop = TargetPlatformVariant({
    TargetPlatform.windows,
    TargetPlatform.linux,
  });

  testWidgets('a drag marks a whole message and copies its lines', (
    tester,
  ) async {
    await open(tester);
    await drag(
      tester,
      tester.getTopLeft(words('Result')) + const Offset(1, 2),
      tester.getBottomRight(words('The end.')) + const Offset(-1, -2),
    );
    await copy(tester);
    expect(
      copied.single,
      'Result\n\n'
      'The build is fixed now.\nIt took a while.\n\n'
      '• one item\n• another item\n  1. inside\n\n'
      'Name\tState\napp\tdone\n\n'
      "void main() {\n  print('a line that is much longer than the view is "
      "wide, so it scrolls');\n}\n\n"
      'The end.',
    );
  }, variant: desktop);

  testWidgets('a drag marks from the middle of one line to another', (
    tester,
  ) async {
    await open(tester);
    final from = tester.getRect(words('The build is'));
    final to = tester.getRect(words('another item'));
    await drag(
      tester,
      from.topLeft + const Offset(1, 2),
      // Halfway through the letters, each of which is a square in tests.
      Offset(to.left + 14.0 * 7, to.center.dy),
    );
    await copy(tester);
    expect(
      copied.single,
      'The build is fixed now.\nIt took a while.\n\n• one item\n• another',
    );
    // Only one message is marked at a time.
    await drag(
      tester,
      tester.getTopLeft(words('Another message')) + const Offset(1, 2),
      tester.getBottomRight(words('Another message')) - const Offset(1, 2),
    );
    await copy(tester);
    expect(copied.last, 'Another message');
    await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.keyA);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    await copy(tester);
    expect(copied.last, 'Another message');
  }, variant: desktop);

  testWidgets('code scrolls sideways and keeps its button', (tester) async {
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    await open(tester, scroll: scroll);
    final code = words('void main');
    final before = tester.getTopLeft(code);
    await tester.dragFrom(
      before + const Offset(200, 10),
      const Offset(-120, 0),
    );
    await tester.pumpAndSettle();
    expect(tester.getTopLeft(code).dx, lessThan(before.dx - 50));
    await tester.tap(find.byTooltip('Copy code'));
    expect(copied.single, startsWith('void main() {\n'));
    // The wheel moves the chat, also while something is marked.
    final mouse = await tester.startGesture(
      tester.getTopLeft(words('The build is')) + const Offset(1, 2),
      kind: PointerDeviceKind.mouse,
    );
    await mouse.moveBy(const Offset(60, 0));
    await tester.pump();
    await tester.sendEventToBinding(
      PointerScrollEvent(
        position: tester.getCenter(words('The build is')),
        scrollDelta: const Offset(0, 60),
      ),
    );
    await tester.pump();
    expect(scroll.offset, 60);
    await mouse.moveTo(
      tester.getBottomRight(words('The end.')) - const Offset(1, 2),
    );
    await tester.pump();
    await mouse.up();
    await tester.pump(const Duration(milliseconds: 400));
    await copy(tester);
    expect(copied.last, startsWith('The build is fixed'));
    expect(copied.last, endsWith('The end.'));
  }, variant: desktop);

  testWidgets('the menu of the group chat copies marked lines', (tester) async {
    await open(tester);
    final rooms = Rooms()
      ..unread = 0
      ..say('First line\nSecond line')
      ..report('A paragraph\n\n- an item');
    rooms.host.memory.selectedRoom = '';
    await tester.pumpWidget(rooms.panel());
    await settle(tester);
    Future<void> copyMarked(String from, String to) async {
      await drag(
        tester,
        tester.getTopLeft(words(from)) + const Offset(1, 2),
        tester.getBottomRight(words(to)) - const Offset(1, 2),
      );
      await tester.tap(
        words(from),
        buttons: kSecondaryButton,
        kind: PointerDeviceKind.mouse,
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Copy'));
      await tester.pumpAndSettle();
    }

    expect(
      tester.widget<RichText>(words('A paragraph')).selectionColor,
      ManagementColors.selection,
    );
    await copyMarked('A paragraph', 'an item');
    expect(copied.last, 'A paragraph\n\n• an item');
    await copyMarked('First line', 'Second line');
    expect(copied.last, 'First line\nSecond line');
    await close(tester);
  }, variant: desktop);

  testWidgets('a chat of a Bot marks a whole answer too', (tester) async {
    await open(tester);
    final host = Host();
    host.events.addAll([
      {'kind': 'userPrompt', 'text': 'question'},
      update({
        'sessionUpdate': 'agent_message_chunk',
        'content': {'type': 'text', 'text': 'A paragraph\n\n- an item'},
      }),
      {'kind': 'promptFinished', 'stopReason': 'end_turn', 'elapsedMs': 1},
    ]);
    await tester.pumpWidget(chat(host));
    await wait(tester);
    await drag(
      tester,
      tester.getTopLeft(words('A paragraph')) + const Offset(1, 2),
      tester.getBottomRight(words('an item')) - const Offset(1, 2),
    );
    await copy(tester);
    expect(copied.last, 'A paragraph\n\n• an item');
    await close(tester);
  }, variant: desktop);

  testWidgets('code and quotes in a line show that they are marked', (
    tester,
  ) async {
    final key = GlobalKey();
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData.dark(),
        home: Scaffold(
          body: RepaintBoundary(
            key: key,
            child: const ManagementMarkdown(source: '`a b`'),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    // Letters are squares in tests, so the ground alone is between the words.
    Future<Color> ground() async {
      final box = key.currentContext!.findRenderObject()!;
      final color = await tester.runAsync(() async {
        final image = await (box as RenderRepaintBoundary).toImage();
        final data = (await image.toByteData())!;
        final line = tester.getRect(words('a b'));
        final origin = tester.getTopLeft(find.byKey(key));
        final at = line.centerLeft - origin + const Offset(21, 0);
        final byte = (at.dy.floor() * image.width + at.dx.floor()) * 4;
        return Color.fromARGB(
          data.getUint8(byte + 3),
          data.getUint8(byte),
          data.getUint8(byte + 1),
          data.getUint8(byte + 2),
        );
      });
      return color!;
    }

    final before = await ground();
    tester
        .state<SelectableRegionState>(find.byType(SelectableRegion))
        .selectAll();
    await tester.pump();
    final after = await ground();
    expect(after.b - after.r, greaterThan(before.b - before.r + 0.2));
  });

  testWidgets('what the user wrote to a Bot is marked in the same blue', (
    tester,
  ) async {
    await open(tester);
    final host = Host();
    host.events.add({'kind': 'userPrompt', 'text': 'question'});
    await tester.pumpWidget(chat(host));
    await wait(tester);
    final question = find.descendant(
      of: find.widgetWithText(SelectableText, 'question'),
      matching: find.byType(EditableText),
    );
    expect(
      tester.widget<EditableText>(question).selectionColor,
      ManagementColors.selection,
    );
    await close(tester);
  });

  test('marked words stay readable on the ground of every entry', () {
    double contrast(Color a, Color b) {
      final (one, two) = (a.computeLuminance(), b.computeLuminance());
      return (math.max(one, two) + 0.05) / (math.min(one, two) + 0.05);
    }

    for (final colors in const [ColorScheme.dark(), ColorScheme.light()]) {
      for (final kind in ManagementEntryKind.values) {
        final ground = Color.alphaBlend(
          kind.decoration(colors)?.color ?? Colors.transparent,
          colors.surface,
        );
        final marked = Color.alphaBlend(ManagementColors.selection, ground);
        expect(contrast(colors.onSurface, marked), greaterThan(4.5));
        expect(
          contrast(ground, marked),
          greaterThan(colors.brightness == .dark ? 2.2 : 1.8),
          reason: '${colors.brightness} $kind',
        );
      }
    }
  });
}
