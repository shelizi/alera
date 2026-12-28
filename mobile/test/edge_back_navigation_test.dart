import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/edge_back_navigation.dart';
import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_editor_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

class _Harness {
  final navigator = GlobalKey<NavigatorState>();
  final observer = AleraRouteObserver();

  Future<void> mount(
    WidgetTester tester, {
    EdgeInsets systemGestureInsets = EdgeInsets.zero,
    Widget? page,
    TargetPlatform platform = TargetPlatform.android,
  }) async {
    await tester.pumpWidget(
      ProviderScope(
        child: MaterialApp(
          navigatorKey: navigator,
          navigatorObservers: [observer],
          theme: buildAleraMobileDarkTheme().copyWith(platform: platform),
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(context)
                .copyWith(systemGestureInsets: systemGestureInsets),
            child: AleraEdgeBackNavigation(
              navigatorKey: navigator,
              routeObserver: observer,
              child: child!,
            ),
          ),
          home: const Scaffold(body: Center(child: Text('Host list'))),
        ),
      ),
    );
    await tester.pumpAndSettle();
    if (page != null) await push(tester, page);
  }

  Future<void> push(WidgetTester tester, Widget page) async {
    navigator.currentState!.push(MaterialPageRoute<void>(builder: (_) => page));
    await tester.pumpAndSettle();
  }
}

Widget _page([String title = 'Workspace']) => Scaffold(
  appBar: AppBar(title: Text(title)),
  body: const SizedBox.expand(),
);

Future<void> _swipe(
  WidgetTester tester, {
  bool right = false,
  double distance = 150,
}) async {
  final width = tester.view.physicalSize.width / tester.view.devicePixelRatio;
  await tester.timedDragFrom(
    Offset(right ? width - 4 : 4, 300),
    Offset(right ? -distance : distance, 0),
    const Duration(milliseconds: 500),
  );
  await tester.pumpAndSettle();
}

class _FolderPage extends StatefulWidget {
  const _FolderPage();

  @override
  State<_FolderPage> createState() => _FolderPageState();
}

class _FolderPageState extends State<_FolderPage> {
  bool _inFolder = true;

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: !_inFolder,
    onPopInvokedWithResult: (popped, _) {
      if (!popped) setState(() => _inFolder = false);
    },
    child: _page(_inFolder ? 'Folder' : 'Root'),
  );
}

void main() {
  testWidgets(
    'edge back wins over a horizontal child but center stays native',
    (tester) async {
      final app = _Harness();
      final scroll = ScrollController();
      addTearDown(scroll.dispose);
      await app.mount(
        tester,
        page: Scaffold(
          appBar: AppBar(title: const Text('Graph')),
          body: SingleChildScrollView(
            controller: scroll,
            scrollDirection: Axis.horizontal,
            child: const SizedBox(width: 2000, height: 500),
          ),
        ),
      );
      await tester.dragFrom(const Offset(400, 300), const Offset(-200, 0));
      await tester.pumpAndSettle();
      expect(scroll.offset, greaterThan(0));
      await _swipe(tester, right: true);
      expect(find.text('Host list'), findsOneWidget);
    },
  );

  testWidgets('dismissible sheet returns to its page without popping page', (
    tester,
  ) async {
    final app = _Harness();
    await app.mount(tester, page: _page());
    showModalBottomSheet<void>(
      context: tester.element(find.text('Workspace')),
      builder: (_) => const SizedBox(height: 500, child: Text('Actions')),
    );
    await tester.pumpAndSettle();
    final width = tester.view.physicalSize.width / tester.view.devicePixelRatio;
    final height =
        tester.view.physicalSize.height / tester.view.devicePixelRatio;
    await tester.timedDragFrom(
      Offset(width - 4, height - 140),
      const Offset(-150, 0),
      const Duration(milliseconds: 500),
    );
    await tester.pumpAndSettle();
    expect(find.text('Actions'), findsNothing);
    expect(find.text('Workspace'), findsOneWidget);
    await _swipe(tester);
    expect(find.text('Host list'), findsOneWidget);
  });

  testWidgets('non-dismissible sheet retains its explicit guard', (
    tester,
  ) async {
    final app = _Harness();
    await app.mount(tester, page: _page());
    showModalBottomSheet<void>(
      context: tester.element(find.text('Workspace')),
      isDismissible: false,
      enableDrag: false,
      builder: (_) =>
          const SizedBox(height: 500, child: Text('Required action')),
    );
    await tester.pumpAndSettle();
    await _swipe(tester);
    expect(find.text('Required action'), findsOneWidget);
    app.navigator.currentState!.pop();
    await tester.pumpAndSettle();
    expect(find.text('Workspace'), findsOneWidget);
  });

  testWidgets('left and right edge return exactly one route', (tester) async {
    final app = _Harness();
    await app.mount(tester, page: _page());
    await app.push(tester, _page('Terminal'));
    await _swipe(tester);
    expect(find.text('Workspace'), findsOneWidget);
    expect(find.text('Terminal'), findsNothing);
    await _swipe(tester, right: true);
    expect(find.text('Host list'), findsOneWidget);
    // The host list is the app root, not an exit or close-session action.
    await _swipe(tester);
    expect(find.text('Host list'), findsOneWidget);
  });

  testWidgets('page tracks both edges and reveals the previous route', (
    tester,
  ) async {
    final app = _Harness();
    await app.mount(tester, page: _page());
    final title = find.text('Workspace');
    final original = tester.getCenter(title);
    final left = await tester.startGesture(const Offset(4, 300));
    await left.moveBy(const Offset(56, 0));
    await tester.pump();
    expect(tester.getCenter(title).dx, greaterThan(original.dx + 35));
    expect(find.text('Host list'), findsOneWidget);
    expect(find.byIcon(Icons.chevron_left), findsNothing);
    await left.moveBy(const Offset(-24, 0));
    await tester.pump();
    expect(tester.getCenter(title).dx, closeTo(original.dx + 32, 2));
    await left.up();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 60));
    expect(tester.getCenter(title).dx, lessThan(original.dx + 32));
    await tester.pumpAndSettle();
    expect(tester.getCenter(title), original);
    expect(find.text('Host list'), findsNothing);

    final width = tester.view.physicalSize.width / tester.view.devicePixelRatio;
    final right = await tester.startGesture(Offset(width - 4, 300));
    await right.moveBy(const Offset(-150, 0));
    await tester.pump();
    expect(tester.getCenter(title).dx, lessThan(original.dx - 100));
    expect(find.text('Host list'), findsOneWidget);
    expect(find.byIcon(Icons.chevron_right), findsNothing);
    await right.up();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 30));
    expect(tester.getCenter(title).dx, lessThan(original.dx - 150));
    await tester.pumpAndSettle();
    expect(find.text('Workspace'), findsNothing);
    expect(find.text('Host list'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('short drag and reversal do not navigate', (tester) async {
    final app = _Harness();
    await app.mount(tester, page: _page());
    await _swipe(tester, distance: 24);
    expect(find.text('Workspace'), findsOneWidget);
    final gesture = await tester.startGesture(const Offset(4, 300));
    await gesture.moveBy(const Offset(125, 0));
    await tester.pump();
    await gesture.moveBy(const Offset(-110, 0));
    await tester.pump();
    await gesture.up();
    await tester.pumpAndSettle();
    expect(find.text('Workspace'), findsOneWidget);
  });

  testWidgets('central horizontal scrolling stays with the content', (
    tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    final app = _Harness();
    await app.mount(
      tester,
      page: Scaffold(
        appBar: AppBar(title: const Text('Diff')),
        body: SingleChildScrollView(
          controller: controller,
          scrollDirection: Axis.horizontal,
          child: const SizedBox(width: 1800, height: 500),
        ),
      ),
    );
    await tester.dragFrom(const Offset(400, 300), const Offset(-200, 0));
    await tester.pumpAndSettle();
    expect(controller.offset, greaterThan(0));
    expect(find.text('Diff'), findsOneWidget);
  });

  testWidgets('vertical edge drag stays with the scrolling list', (
    tester,
  ) async {
    final controller = ScrollController();
    addTearDown(controller.dispose);
    final app = _Harness();
    await app.mount(
      tester,
      page: Scaffold(
        appBar: AppBar(title: const Text('Files')),
        body: ListView.builder(
          controller: controller,
          itemCount: 100,
          itemBuilder: (_, index) => ListTile(title: Text('File $index')),
        ),
      ),
    );
    await tester.dragFrom(const Offset(4, 300), const Offset(0, -150));
    await tester.pumpAndSettle();
    expect(controller.offset, greaterThan(0));
    expect(find.text('Files'), findsOneWidget);
  });

  testWidgets('delivered edge touches work even with Android gesture insets', (
    tester,
  ) async {
    final app = _Harness();
    await app.mount(
      tester,
      page: _page(),
      systemGestureInsets: const EdgeInsets.symmetric(horizontal: 24),
    );
    await app.push(tester, _page('Terminal'));
    // Some devices deliver a Flutter touch even within the reported inset.
    await _swipe(tester);
    expect(find.text('Workspace'), findsOneWidget);
    // The app-owned strip just inside the system area is also available.
    final width = tester.view.physicalSize.width / tester.view.devicePixelRatio;
    await tester.timedDragFrom(
      Offset(width - 38, 300),
      const Offset(-150, 0),
      const Duration(milliseconds: 500),
    );
    await tester.pumpAndSettle();
    expect(find.text('Host list'), findsOneWidget);
  });

  testWidgets('system interception cancels the fallback without a double pop', (
    tester,
  ) async {
    final app = _Harness();
    await app.mount(
      tester,
      page: _page(),
      systemGestureInsets: const EdgeInsets.symmetric(horizontal: 24),
    );
    await app.push(tester, _page('Terminal'));
    final gesture = await tester.startGesture(const Offset(4, 300));
    await gesture.moveBy(const Offset(140, 0));
    await tester.pump();
    // Android steals the touch, then sends its native back event.
    await gesture.cancel();
    await tester.pumpAndSettle();
    expect(find.text('Terminal'), findsOneWidget);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(find.text('Workspace'), findsOneWidget);
    expect(find.text('Terminal'), findsNothing);
    expect(find.text('Host list'), findsNothing);
  });

  testWidgets('edge back hides the keyboard before leaving the page', (
    tester,
  ) async {
    final focus = FocusNode();
    addTearDown(focus.dispose);
    addTearDown(tester.view.resetViewInsets);
    final app = _Harness();
    await app.mount(
      tester,
      page: Scaffold(
        appBar: AppBar(title: const Text('Composer')),
        body: TextField(focusNode: focus),
      ),
    );
    await tester.enterText(find.byType(TextField), 'draft');
    expect(focus.hasFocus, isTrue);
    tester.view.viewInsets = const FakeViewPadding(bottom: 200);
    await tester.pumpAndSettle();
    await _swipe(tester);
    expect(focus.hasFocus, isFalse);
    expect(find.text('Composer'), findsOneWidget);
    expect(find.text('draft'), findsOneWidget);
    tester.view.resetViewInsets();
    await tester.pumpAndSettle();
    await _swipe(tester);
    expect(find.text('Host list'), findsOneWidget);
  });

  testWidgets('ios edge back lets a guarded page go up one level first', (
    tester,
  ) async {
    final app = _Harness();
    await app.mount(
      tester,
      platform: TargetPlatform.iOS,
      page: const _FolderPage(),
    );
    await _swipe(tester, right: true);
    expect(find.text('Folder'), findsOneWidget);
    await _swipe(tester);
    expect(find.text('Root'), findsOneWidget);
    // Without a guard the gesture of iOS itself leaves the page, once.
    await _swipe(tester, distance: 600);
    expect(find.text('Host list'), findsOneWidget);
  });

  testWidgets('edge back does not dismiss a confirmation dialog', (
    tester,
  ) async {
    final app = _Harness();
    await app.mount(tester, page: _page());
    showDialog<void>(
      context: tester.element(find.text('Workspace')),
      barrierDismissible: false,
      builder: (_) => const AlertDialog(title: Text('Confirm action')),
    );
    await tester.pumpAndSettle();
    await _swipe(tester);
    expect(find.text('Confirm action'), findsOneWidget);
    app.navigator.currentState!.pop();
    await tester.pumpAndSettle();
    expect(find.text('Workspace'), findsOneWidget);
  });

  testWidgets('new route during drag is not accidentally dismissed', (
    tester,
  ) async {
    final app = _Harness();
    await app.mount(tester, page: _page());
    final gesture = await tester.startGesture(const Offset(4, 300));
    await gesture.moveBy(const Offset(150, 0));
    await tester.pump();
    await app.push(tester, _page('New route'));
    await gesture.up();
    await tester.pumpAndSettle();
    expect(find.text('New route'), findsOneWidget);
  });

  testWidgets('dirty editor confirms discard instead of losing draft', (
    tester,
  ) async {
    final app = _Harness();
    await app.mount(
      tester,
      page: const WorkspaceTextEditorScreen(
        hostId: 'host',
        workspaceId: 'workspace',
        relativePath: 'notes.txt',
        originalText: 'original',
        originalSha256: 'original-hash',
      ),
    );
    final field = find.byKey(const ValueKey('workspace-text-editor'));
    await tester.enterText(field, 'unsaved draft');
    FocusManager.instance.primaryFocus?.unfocus();
    await tester.pumpAndSettle();
    // Use the app-bar area, outside the editor's own horizontal scroll view.
    await tester.timedDragFrom(
      const Offset(4, 32),
      const Offset(150, 0),
      const Duration(milliseconds: 500),
    );
    await tester.pumpAndSettle();
    expect(find.text('Discard edits?'), findsOneWidget);
    await tester.tap(find.text('Keep editing'));
    await tester.pumpAndSettle();
    expect(tester.widget<TextField>(field).controller!.text, 'unsaved draft');
    await tester.timedDragFrom(
      const Offset(4, 32),
      const Offset(150, 0),
      const Duration(milliseconds: 500),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Discard'));
    await tester.pumpAndSettle();
    expect(find.text('Host list'), findsOneWidget);
  });
}
