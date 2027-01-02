import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

import 'management_rooms_test.dart' hide main;

const _long = ManagementOpenPlace(
  project: 'A project with quite a long name',
  worktree: 'a-worktree-that-also-has-a-long-name',
  branch: 'fix/login',
);

Widget _panel(double width, {Widget? place, bool phone = false}) => MaterialApp(
  home: Scaffold(
    body: SizedBox(
      width: width,
      height: 600,
      child: ManagementAgentPanel(
        client: Rooms().host.client,
        memory: Rooms().host.memory,
        page: !phone,
        expanded: true,
        openPlace: place,
        mobileAccess: phone
            ? {
                'providers': <String>[],
                'enabled': true,
                'mode': 'control',
                'canControl': true,
                'canReview': false,
              }
            : null,
        onToggleSize: phone ? () {} : null,
        onClose: () {},
      ),
    ),
  ),
);

void main() {
  final open = find.byKey(const Key('management-open-place'));

  testWidgets('the title says where the window is', (tester) async {
    await tester.pumpWidget(
      _panel(
        760,
        place: const ManagementOpenPlace(
          project: 'Alera',
          worktree: 'main',
          branch: 'main',
        ),
      ),
    );
    await settle(tester);
    expect(find.text('Alera › main'), findsOneWidget);
    expect(find.byTooltip('Currently open\nAlera › main'), findsOneWidget);
    final title = tester.getRect(find.text('Management Agent'));
    final place = tester.getRect(open);
    expect(place.left, greaterThan(title.right));
    expect(place.center.dy, closeTo(title.center.dy, 6));

    await tester.pumpWidget(_panel(760));
    await settle(tester);
    expect(open, findsNothing);
    await close(tester);
  });

  testWidgets('a narrow tab of Classic does not name the panel twice', (
    tester,
  ) async {
    await tester.pumpWidget(_panel(420, place: _long));
    await settle(tester);
    expect(find.text('Management Agent'), findsNothing);
    expect(open, findsOneWidget);
    expect(find.byTooltip('Refresh'), findsOneWidget);
    expect(find.byTooltip('Settings'), findsOneWidget);
    await close(tester);
  });

  testWidgets('a long place gives way and its tooltip has all of it', (
    tester,
  ) async {
    for (final width in [300.0, 420.0, 760.0]) {
      await tester.pumpWidget(_panel(width, place: _long));
      await settle(tester);
      expect(tester.takeException(), isNull, reason: '$width');
      expect(find.byTooltip('Settings').hitTestable(), findsOneWidget);
      expect(
        find.byTooltip(
          'Currently open\n'
          'A project with quite a long name › '
          'a-worktree-that-also-has-a-long-name\n'
          'fix/login',
        ),
        findsOneWidget,
      );
    }
    await close(tester);
  });

  testWidgets('a phone has it below the name of the chat', (tester) async {
    tester.view
      ..physicalSize = const Size(380, 700)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(_panel(380, phone: true));
    await settle(tester);
    final selector = find.byKey(const Key('management-session-selector'));
    final before = tester.getSize(selector);
    await tester.pumpWidget(_panel(380, phone: true, place: _long));
    await settle(tester);
    expect(find.descendant(of: selector, matching: open), findsOneWidget);
    // The messages keep their height.
    expect(tester.getSize(selector), before);
    expect(tester.takeException(), isNull);
    await close(tester);
  });
}
