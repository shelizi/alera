import 'dart:convert';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/src/management_attachments.dart';
import 'package:alera_management_ui/src/management_file_access.dart';
import 'package:alera_management_ui/src/management_picture_slider.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

final _pixel = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==',
);
final _slider = find.byType(ManagementPictureSlider);
final _next = find.byTooltip('Next Picture');
final _previous = find.byTooltip('Previous Picture');

List<ManagementAttachment> _files(List<String> names, {String id = 'm'}) =>
    ManagementAttachment.listFrom([
      for (final name in names)
        {'name': name, 'image': name.endsWith('.png'), 'ref': name},
    ], messageId: id);

Future<void> _show(
  WidgetTester tester,
  Widget child, {
  Uint8List? Function(String ref)? content,
}) async {
  final access = ManagementFileAccess(
    platform: () => const ManagementChatPlatform(),
    local: false,
    fetch: (item, _) async => content == null ? _pixel : content(item.ref!),
  );
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: ManagementFileScope(access: access, child: child),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Widget _chips(List<ManagementAttachment> items) => Align(
  alignment: Alignment.topLeft,
  child: ManagementAttachmentChips(items: items, localFiles: false),
);

void main() {
  testWidgets('several pictures take turns below the other files', (
    tester,
  ) async {
    await _show(
      tester,
      _chips(_files(['a.png', 'notes.txt', 'b.png', 'plan.md', 'c.png'])),
    );
    final frame = tester.getRect(_slider);
    for (final name in ['notes.txt', 'plan.md']) {
      expect(tester.getRect(find.text(name)).bottom, lessThan(frame.top));
    }
    expect(find.bySemanticsLabel('a.png'), findsOneWidget);
    expect(find.text('1 / 3'), findsOneWidget);
    expect(_previous, findsNothing);

    await tester.tap(_next);
    await tester.pumpAndSettle();
    expect(find.bySemanticsLabel('a.png'), findsNothing);
    expect(find.bySemanticsLabel('b.png'), findsOneWidget);
    await tester.tap(_next);
    await tester.pumpAndSettle();
    expect(find.text('3 / 3'), findsOneWidget);
    expect(_next, findsNothing);
    expect(tester.getRect(_slider), frame);

    await tester.tap(_previous);
    await tester.pumpAndSettle();
    // A click opens the picture that shows.
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 100)),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byType(Image));
    await tester.pumpAndSettle();
    expect(
      find.descendant(of: find.byType(Dialog), matching: find.text('b.png')),
      findsOneWidget,
    );
  });

  testWidgets('one picture needs nothing to switch', (tester) async {
    await _show(tester, _chips(_files(['notes.txt', 'a.png'])));
    expect(_slider, findsNothing);
    // Only one that is still on its way to the Host is dimmed.
    final dimmed = find.ancestor(
      of: find.byType(Image),
      matching: find.byType(Opacity),
    );
    expect(tester.widget<Opacity>(dimmed.first).opacity, 1);
    expect(
      tester.getRect(find.byType(Image)).top,
      greaterThan(tester.getRect(find.text('notes.txt')).bottom),
    );
  });

  testWidgets('a phone swipes, and a narrow chat makes the frame narrower', (
    tester,
  ) async {
    await _show(
      tester,
      Align(
        alignment: Alignment.topLeft,
        child: SizedBox(width: 240, child: _chips(_files(['a.png', 'b.png']))),
      ),
    );
    expect(tester.getSize(_slider), const Size(240, 180));
    await tester.fling(_slider, const Offset(-120, 0), 800);
    await tester.pumpAndSettle();
    expect(find.text('2 / 2'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a picture that cannot be shown keeps its name and its turn', (
    tester,
  ) async {
    await _show(
      tester,
      _chips(_files(['large.png', 'b.png'])),
      content: (ref) => ref == 'large.png' ? null : _pixel,
    );
    expect(find.text('large.png'), findsOneWidget);
    final frame = tester.getRect(_slider);
    await tester.tap(_next);
    await tester.pumpAndSettle();
    expect(find.byType(Image), findsOneWidget);
    expect(tester.getRect(_slider), frame);
  });

  testWidgets('a message that was scrolled away shows the same picture again', (
    tester,
  ) async {
    final scroll = ScrollController();
    addTearDown(scroll.dispose);
    await _show(
      tester,
      ListView(
        controller: scroll,
        children: [
          _chips(_files(['a.png', 'b.png'], id: 'one')),
          _chips(_files(['a.png', 'b.png'], id: 'two')),
          const SizedBox(height: 5000),
        ],
      ),
    );
    await tester.tap(_next.first);
    await tester.pumpAndSettle();
    scroll.jumpTo(4000);
    await tester.pumpAndSettle();
    expect(_slider, findsNothing);
    scroll.jumpTo(0);
    await tester.pumpAndSettle();
    expect(find.text('2 / 2'), findsOneWidget);
    expect(find.text('1 / 2'), findsOneWidget);
    expect(
      tester.getRect(find.text('2 / 2')).top,
      lessThan(tester.getRect(find.text('1 / 2')).top),
    );
  });
}
