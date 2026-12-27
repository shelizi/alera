import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/edge_back_navigation.dart';
import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tab_swipe_region.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

// The group chat with its Host, as the package tests it.
import '../../packages/alera_management_ui/test/management_rooms_test.dart'
    show Rooms;

final _replying = find.textContaining('↪');

/// The group chat in its sheet, above a page whose tabs change with a finger.
class _Phone {
  final navigator = GlobalKey<NavigatorState>();
  final observer = AleraRouteObserver();
  final switched = <int>[];
  final rooms = Rooms()..host.memory.selectedRoom = '';

  Future<void> open(WidgetTester tester) async {
    tester.view.physicalSize = const Size(400, 800);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    rooms.report('Some words that reach from one side of it to the other side');
    await tester.pumpWidget(
      MaterialApp(
        navigatorKey: navigator,
        navigatorObservers: [observer],
        theme: buildAleraMobileDarkTheme().copyWith(
          platform: TargetPlatform.android,
        ),
        builder: (context, child) => AleraEdgeBackNavigation(
          navigatorKey: navigator,
          routeObserver: observer,
          child: child!,
        ),
        home: Scaffold(
          body: WorkspaceTabSwipeRegion(
            onSwitch: switched.add,
            child: const SizedBox.expand(child: Text('Host list')),
          ),
        ),
      ),
    );
    final app = rooms.panel(expanded: false, phone: true) as MaterialApp;
    final chat = ((app.home! as Scaffold).body! as SizedBox).child!;
    showModalBottomSheet<void>(
      context: navigator.currentContext!,
      isScrollControlled: true,
      useSafeArea: true,
      builder: (_) => FractionallySizedBox(heightFactor: 1, child: chat),
    );
    await tester.pumpAndSettle();
  }

  Future<void> swipe(WidgetTester tester, double from, double by) async {
    final y = tester
        .getCenter(find.textContaining('Some words', findRichText: true).first)
        .dy;
    await tester.timedDragFrom(
      Offset(from, y),
      Offset(by, 0),
      const Duration(milliseconds: 300),
    );
    await tester.pumpAndSettle();
  }

  Future<void> close(WidgetTester tester) async {
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pump();
  }
}

void main() {
  testWidgets('a finger in the middle answers and leaves the chat open', (
    tester,
  ) async {
    final phone = _Phone();
    await phone.open(tester);
    await phone.swipe(tester, 200, -120);
    expect(_replying, findsOneWidget);
    expect(phone.switched, isEmpty);
    // To the right nothing happens.
    await phone.swipe(tester, 200, 120);
    expect(_replying, findsOneWidget);
    expect(phone.switched, isEmpty);
    await phone.close(tester);
  });

  for (final (side, from, by) in [
    ('right', 396.0, -150.0),
    ('left', 4.0, 150.0),
  ]) {
    testWidgets('from the $side side it goes back and answers nothing', (
      tester,
    ) async {
      final phone = _Phone();
      await phone.open(tester);
      await phone.swipe(tester, from, by);
      expect(_replying, findsNothing);
      expect(find.byKey(const Key('management-room-input')), findsNothing);
      expect(find.text('Host list'), findsOneWidget);
      expect(phone.switched, isEmpty);
      // Below the chat the tabs change as before.
      await tester.timedDragFrom(
        const Offset(200, 400),
        const Offset(-150, 0),
        const Duration(milliseconds: 300),
      );
      await tester.pumpAndSettle();
      expect(phone.switched, [1]);
      await phone.close(tester);
    });
  }

  testWidgets('a short pull from the right side does neither', (tester) async {
    final phone = _Phone();
    await phone.open(tester);
    await phone.swipe(tester, 396, -60);
    expect(_replying, findsNothing);
    expect(find.byKey(const Key('management-room-input')), findsOneWidget);
    await phone.close(tester);
  });
}
