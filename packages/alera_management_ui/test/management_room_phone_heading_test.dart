import 'dart:io';

import 'package:alera_management_ui/src/management_localizations.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

Rooms _rooms({String delivery = 'answering'}) {
  final rooms = Rooms()
    ..unread = 0
    ..host.memory.selectedRoom = ''
    ..extra = {
      'features': ['recall'],
    };
  rooms.say(
    'Tidy it up',
    more: {
      'author': 'user',
      'authorName': 'You',
      'target': {'kind': 'bot', 'id': bot, 'name': 'Scout'},
      'delivery': delivery,
      // Of today, so only the time of day shows.
      'createdAt': DateTime.now().toIso8601String(),
    },
  );
  return rooms;
}

Future<void> _show(
  WidgetTester tester,
  Rooms rooms,
  double width, {
  double scale = 1,
}) async {
  tester.view
    ..physicalSize = Size(width, 720)
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  tester.platformDispatcher
    ..textScaleFactorTestValue = scale
    ..alwaysUse24HourFormatTestValue = true;
  addTearDown(tester.platformDispatcher.clearAllTestValues);
  await tester.pumpWidget(
    ManagementLocaleScope(
      locale: const Locale('zh', 'TW'),
      child: rooms.panel(
        phone: true,
        expanded: false,
        width: width,
        height: 720,
      ),
    ),
  );
  await settle(tester);
}

Finder get _copy => find.widgetWithIcon(IconButton, Icons.copy);

/// The test font makes Latin letters and digits about twice as wide as a phone
/// shows them, so what stands in one row is measured with the font of Android.
Future<void> _loadRoboto() async {
  final fonts =
      '${Platform.environment['FLUTTER_ROOT']}/bin/cache/artifacts/material_fonts';
  final roboto = FontLoader('Roboto');
  for (final weight in ['regular', 'medium']) {
    roboto.addFont(
      File('$fonts/roboto-$weight.ttf')
          .readAsBytes()
          .then((bytes) => bytes.buffer.asByteData()),
    );
  }
  await roboto.load();
}

void main() {
  setUpAll(_loadRoboto);

  testWidgets('an own message on its way has one heading row', (tester) async {
    await _show(tester, _rooms(), 412);

    final row = tester.getCenter(_copy).dy;
    for (final part in [find.text('你'), find.text('收回'), arrow]) {
      expect(tester.getCenter(part).dy, closeTo(row, 4));
    }
    for (final button in [_copy, arrow]) {
      expect(tester.getSize(button).width, greaterThanOrEqualTo(44));
      expect(tester.getSize(button).height, greaterThanOrEqualTo(40));
    }
    expect(
      tester.getRect(_copy).left -
          tester.getRect(find.widgetWithText(TextButton, '收回')).right,
      greaterThanOrEqualTo(8),
    );
    expect(tester.takeException(), isNull);
    await close(tester);
  });

  // The buttons may take a second row here.
  testWidgets('at 360 the state stays beside the name', (tester) async {
    await _show(tester, _rooms(), 360);

    final name = tester.getCenter(find.text('你')).dy;
    expect(tester.getCenter(find.text('收回')).dy, closeTo(name, 4));
    for (final button in [_copy, arrow]) {
      expect(tester.getCenter(button).dy - name, lessThanOrEqualTo(44));
      expect(tester.getRect(button).right, lessThanOrEqualTo(360));
    }
    expect(tester.takeException(), isNull);
    await close(tester);
  });

  testWidgets('large text moves to further rows and cuts nothing off', (
    tester,
  ) async {
    await _show(tester, _rooms(), 360, scale: 2);

    for (final part in [find.text('收回'), _copy, arrow]) {
      final rect = tester.getRect(part);
      expect(rect.left, greaterThanOrEqualTo(0));
      expect(rect.right, lessThanOrEqualTo(360));
    }
    expect(tester.takeException(), isNull);
    await close(tester);
  });

  testWidgets('an answered message keeps its words where they were', (
    tester,
  ) async {
    await _show(tester, _rooms(), 412);
    final before = tester.getRect(_copy).height;
    final working = tester.getRect(
      find.text('@Scout Tidy it up', findRichText: true),
    );
    final above = working.top - tester.getRect(_copy).top;
    await close(tester);

    await _show(tester, _rooms(delivery: 'answered'), 412);
    expect(find.text('收回'), findsNothing);
    expect(tester.getRect(_copy).height, before);
    expect(
      tester.getRect(find.text('@Scout Tidy it up', findRichText: true)).top -
          tester.getRect(_copy).top,
      closeTo(above, 1),
    );
    await close(tester);
  });
}
