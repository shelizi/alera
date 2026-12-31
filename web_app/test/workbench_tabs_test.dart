import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_theme.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/kept_terminals.dart';
import 'package:alera_web/src/features/workbench/application/workbench_panes.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/domain/pane_layout.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/tab_strip.dart';
import 'package:alera_web/src/features/workbench/presentation/terminal_area.dart';
import 'package:alera_web/src/features/workbench/presentation/workbench_tab_chip.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:xterm2/xterm.dart';

import 'sidebar_fixture.dart' show agent, fixtureHost;
import 'workbench_tabs_fixture.dart';

/// The titles in each strip, from the first to the last pane.
List<List<String>> _strips(WidgetTester tester) => [
  for (final strip in tester.widgetList<TabStrip>(find.byType(TabStrip)))
    [for (final tab in strip.tabs) tab.title],
];

List<String?> _active(WidgetTester tester) => [
  for (final strip in tester.widgetList<TabStrip>(find.byType(TabStrip)))
    strip.active?.split('\n').elementAtOrNull(1) ?? strip.active,
];

Finder _chip(String title) => find.ancestor(
  of: find.text(title),
  matching: find.byType(WorkbenchTabChip),
);

ProviderContainer _container(WidgetTester tester) =>
    ProviderScope.containerOf(tester.element(find.byType(TerminalArea)));

/// The tests run as on a computer. A phone is another matter.
final _computer = TargetPlatformVariant.only(TargetPlatform.windows);

Future<TabsClient> _open(
  WidgetTester tester, {
  List<String> tabs = const ['one', 'two', 'three'],
  Size window = const Size(1200, 700),
  ThemeData? theme,
  String agentState = 'working',
}) async {
  tester.view
    ..physicalSize = window
    ..devicePixelRatio = 1;
  addTearDown(tester.view.reset);
  final client = TabsClient([for (final tab in tabs) terminalTab(tab)]);
  await tester.pumpWidget(
    tabsApp(
      client,
      agents: [agent('two', tabsWorkspace, state: agentState)],
      theme: theme,
    ),
  );
  _container(tester).read(workbenchPlaceControllerProvider.notifier)
    ..openHost(fixtureHost)
    ..openWorkspace(tabsWorkspace);
  await _settle(tester);
  return client;
}

/// The terminals keep a timer, so nothing ever settles.
Future<void> _settle(WidgetTester tester) async {
  for (var frame = 0; frame < 8; frame++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

Future<void> _drag(WidgetTester tester, String tab, Offset to) async {
  final mouse = await tester.startGesture(
    tester.getCenter(find.text(tab)),
    kind: PointerDeviceKind.mouse,
  );
  await mouse.moveBy(const Offset(30, 0));
  await tester.pump();
  await mouse.moveTo(to);
  await tester.pump();
  await mouse.up();
  await _settle(tester);
}

Future<void> _menu(WidgetTester tester, String tab, String entry) async {
  await tester.tap(find.text(tab), buttons: kSecondaryButton);
  await _settle(tester);
  await tester.tap(find.text(entry));
  await _settle(tester);
}

void main() {
  testWidgets('a terminal behind a chat or in a hidden page is paused', (
    tester,
  ) async {
    final client = await _open(tester);
    const session = 'session-one';
    Future<void> pump({required bool onScreen}) async {
      await tester.pumpWidget(tabsApp(client, onScreen: onScreen));
      await tester.pump(const Duration(seconds: 4));
    }

    await pump(onScreen: true);
    expect(client.pauses, isEmpty);
    await pump(onScreen: false);
    expect(client.pauses, [(session, true)]);
    await pump(onScreen: true);
    expect(client.pauses, [(session, true), (session, false)]);
    // A wide window never lets go of it.
    expect(client.detached, isEmpty);

    client.pauses.clear();
    addTearDown(() => tester.binding.handleAppLifecycleStateChanged(.resumed));
    // Another window has the keyboard, but the page is still seen.
    tester.binding.handleAppLifecycleStateChanged(.inactive);
    await tester.pump(const Duration(seconds: 4));
    expect(client.pauses, isEmpty);
    tester.binding.handleAppLifecycleStateChanged(.hidden);
    await tester.pump(const Duration(seconds: 4));
    expect(client.pauses, [(session, true)]);
    tester.binding.handleAppLifecycleStateChanged(.inactive);
    await tester.pump(const Duration(seconds: 4));
    expect(client.pauses, [(session, true), (session, false)]);
  }, variant: _computer);

  testWidgets('a phone gives the width back two seconds after leaving', (
    tester,
  ) async {
    final client = await _open(tester, window: const Size(390, 800));
    Terminal shown() => tester
        .widget<TerminalView>(find.byType(TerminalView, skipOffstage: false))
        .terminal;
    final first = shown();
    expect(client.attached, ['one']);

    // Back in time, so nothing happens.
    await tester.pumpWidget(tabsApp(client, onScreen: false));
    await tester.pump(const Duration(milliseconds: 1900));
    await tester.pumpWidget(tabsApp(client));
    await tester.pump(const Duration(seconds: 4));
    expect(client.detached, isEmpty);
    expect(client.attached, ['one']);

    await tester.pumpWidget(tabsApp(client, onScreen: false));
    await tester.pump(const Duration(milliseconds: 1900));
    expect(client.detached, isEmpty);
    await tester.pump(const Duration(milliseconds: 100));
    expect(client.detached, ['session-one']);
    await tester.pump(const Duration(seconds: 4));
    // Nothing is left to pause.
    expect(client.pauses, isEmpty);

    client.resized.clear();
    await tester.pumpWidget(tabsApp(client));
    // The old screen is there at once.
    expect(shown(), same(first));
    await _settle(tester);
    expect(client.attached, ['one', 'one']);
    expect(client.resized.last, (first.viewWidth, first.viewHeight));
    expect(first.buffer.getText().trimRight(), 'This is one');
    expect(client.detached, ['session-one']);
  }, variant: _computer);

  testWidgets('coming back to a terminal shows the one that was kept', (
    tester,
  ) async {
    final client = await _open(tester);
    final kept = KeptTerminals(client: client);
    addTearDown(kept.dispose);
    await tester.pumpWidget(tabsApp(client, kept: kept));
    await _settle(tester);
    Terminal shown() =>
        tester.widget<TerminalView>(find.byType(TerminalView)).terminal;

    final first = shown();
    await tester.tap(find.text('two'));
    await _settle(tester);
    expect(shown(), isNot(same(first)));
    // Nothing more comes from the Host for the one that is left.
    expect(client.detached, ['session-one']);
    await tester.tap(find.text('one'));
    await _settle(tester);
    expect(shown(), same(first));
    expect(client.detached, ['session-one', 'session-two']);
  }, variant: _computer);

  testWidgets('an Agent that has not reported has a neutral dot', (
    tester,
  ) async {
    await _open(tester, agentState: 'unknown');
    final dot = tester.widget<AleraStatusDot>(
      find.descendant(of: _chip('two'), matching: find.byType(AleraStatusDot)),
    );
    expect(dot.color, AleraTokens.foregroundMuted);
  }, variant: _computer);

  testWidgets('a tab is dragged to a place, a side and another pane', (
    tester,
  ) async {
    await _open(tester);
    expect(_strips(tester), [
      ['one', 'two', 'three'],
    ]);

    final last = tester.getRect(_chip('three'));
    await _drag(tester, 'one', last.centerRight - const Offset(4, 0));
    expect(_strips(tester), [
      ['two', 'three', 'one'],
    ]);

    await _drag(tester, 'two', const Offset(1180, 400));
    expect(_strips(tester), [
      ['three', 'one'],
      ['two'],
    ]);
    expect(_active(tester).last, 'two');

    // Behind the last tab of the other pane.
    final strip = tester.getRect(find.byType(TabStrip).last);
    await _drag(tester, 'one', strip.centerRight - const Offset(80, 0));
    expect(_strips(tester), [
      ['three'],
      ['two', 'one'],
    ]);

    // The left pane goes away with its only tab.
    await _drag(tester, 'three', const Offset(900, 400));
    expect(_strips(tester), [
      ['two', 'one', 'three'],
    ]);
    expect(_active(tester), ['three']);
    expect(tester.takeException(), isNull);
  }, variant: _computer);

  testWidgets('a name of the user can be given up', (tester) async {
    final client = await _open(tester, tabs: const []);
    client.tabs.addAll([
      for (final (id, source) in [('mine', 'manual'), ('given', 'assigned')])
        .new(
          id: id,
          workspaceId: tabsWorkspace,
          kind: 'terminal',
          title: id,
          payload: {
            'terminalSessionId': 'session-$id',
            'manualTitle': true,
            'agentTitleSource': source,
          },
          updatedAtRevision: '2026-01-01T00:00:00Z',
        ),
    ]);
    _container(tester)
        .invalidate(terminalTabsProvider(fixtureHost, tabsWorkspace));
    await _settle(tester);
    await tester.tap(find.text('given'), buttons: kSecondaryButton);
    await _settle(tester);
    expect(find.text('Change Title'), findsOneWidget);
    expect(find.text('Use Automatic Title'), findsNothing);
    await tester.tapAt(const Offset(900, 600));
    await _settle(tester);
    await _menu(tester, 'mine', 'Use Automatic Title');
    expect(client.automatic, ['mine']);
  }, variant: _computer);

  testWidgets('closing the last tab of a pane closes the pane', (tester) async {
    final client = await _open(tester);
    await _menu(tester, 'one', 'Split Right');
    expect(_strips(tester), [
      ['one', 'two', 'three'],
      ['new'],
    ]);
    await tester.tap(
      find.descendant(of: _chip('new'), matching: find.byIcon(LucideIcons.x)),
    );
    await _settle(tester);
    await tester.tap(find.text('Close Tab'));
    await _settle(tester);
    expect(client.tabs, hasLength(3));
    expect(_strips(tester), [
      ['one', 'two', 'three'],
    ]);
  }, variant: _computer);

  testWidgets('a file stays in its pane and is replaced until it is kept', (
    tester,
  ) async {
    await _open(tester);
    final container = _container(tester);
    final place = container.read(workbenchPlaceControllerProvider.notifier);
    // The changes of a commit need no draft and no file on the Host.
    WorkbenchDocument file(String name) =>
        .new(path: name, commit: '0123456789');
    place.openDocument(tabsWorkspace, file('a'));
    await _settle(tester);
    tester.takeException();
    expect(_strips(tester).single, ['one', 'two', 'three', 'a']);
    Text title() => tester.widget(
      find.descendant(
        of: find.byType(WorkbenchTabChip),
        matching: find.text('a'),
      ),
    );
    expect(title().style?.fontStyle, FontStyle.italic);

    await _menu(tester, 'a', 'Keep Open');
    expect(title().style?.fontStyle, isNot(FontStyle.italic));

    // Closing a file shows the next tab of the same pane.
    final panes = workbenchPanesProvider(fixtureHost, tabsWorkspace);
    container.read(panes.notifier)
      ..open(const .terminal('one'))
      ..put(
        .document(file('a')),
        side: PaneSide.right,
        items: [
          for (final id in ['one', 'two', 'three']) .terminal(id),
          .document(file('a')),
        ],
      )
      ..put(
        const .terminal('two'),
        items: [
          for (final id in ['one', 'two', 'three']) .terminal(id),
          .document(file('a')),
        ],
      )
      ..open(.document(file('a')));
    await _settle(tester);
    await _menu(tester, 'a', 'Close');
    expect(_strips(tester), [
      ['one', 'three'],
      ['two'],
    ]);
    expect(container.read(panes).focused, 1);
  }, variant: _computer);

  testWidgets('the commit graph is a tab that opens once and can be split', (
    tester,
  ) async {
    final client = await _open(tester);
    final container = _container(tester);
    final place = container.read(workbenchPlaceControllerProvider.notifier);
    const file = WorkbenchDocument(path: 'a', commit: '0123456789');
    place
      ..openDocument(tabsWorkspace, file)
      ..openDocument(tabsWorkspace, WorkbenchDocument.commitGraph);
    await _settle(tester);
    tester.takeException();
    // It does not take the place of the file that was open.
    expect(_strips(tester).single, [
      'one', 'two', 'three', 'a', 'Commit Graph', //
    ]);
    expect(find.text('First commit'), findsOneWidget);

    // Choosing a file in it keeps the graph.
    place
      ..openDocument(tabsWorkspace, const .new(path: 'b', commit: '0123456789'))
      ..openDocument(tabsWorkspace, WorkbenchDocument.commitGraph);
    await _settle(tester);
    tester.takeException();
    expect(_strips(tester).single.where((tab) => tab == 'Commit Graph'), [
      'Commit Graph',
    ]);
    expect(_strips(tester).single, contains('b'));

    await tester.tap(find.text('All Branches'));
    await _settle(tester);
    // Favorites are not offered by a Host that does not share them.
    expect(find.textContaining('Favorite Branches'), findsNothing);
    await tester.tap(find.text('HEAD'));
    await _settle(tester);
    expect(client.scopes.last, MobileGitBranchScope.head);

    // The choice is still there after a look at another tab.
    await tester.tap(find.text('one'));
    await _settle(tester);
    expect(find.text('First commit'), findsNothing);
    await tester.tap(find.text('Commit Graph'));
    await _settle(tester);
    final read = client.scopes.length;
    expect(find.text('HEAD'), findsOneWidget);
    expect(client.scopes, hasLength(read));

    await _drag(tester, 'Commit Graph', const Offset(1180, 400));
    expect(_strips(tester).last, ['Commit Graph']);
    expect(find.text('First commit'), findsOneWidget);
    await _menu(tester, 'Commit Graph', 'Close');
    expect(_strips(tester), hasLength(1));
    expect(tester.takeException(), isNull);
  }, variant: _computer);

  testWidgets('tabs that do not fit can be scrolled to', (tester) async {
    await _open(
      tester,
      tabs: [for (var index = 10; index < 40; index++) 'tab $index'],
    );
    final scroll = find.descendant(
      of: find.byType(TabStrip),
      matching: find.byType(SingleChildScrollView),
    );
    ScrollPosition position() =>
        tester.widget<SingleChildScrollView>(scroll).controller!.position;
    expect(position().pixels, 0);
    await tester.tap(find.byTooltip('Scroll Tabs Right'));
    await _settle(tester);
    expect(position().pixels, greaterThan(100));

    final panes = workbenchPanesProvider(fixtureHost, tabsWorkspace);
    _container(tester).read(panes.notifier).open(const .terminal('tab 39'));
    await _settle(tester);
    expect(
      tester.getRect(_chip('tab 39')).right,
      lessThan(tester.getRect(scroll).right),
    );
  }, variant: _computer);

  testWidgets('a phone shows one pane with every tab and keys below', (
    tester,
  ) async {
    final client = await _open(
      tester,
      window: const Size(390, 700),
      theme: buildAleraWebTheme(),
    );
    _container(tester)
        .read(workbenchPanesProvider(fixtureHost, tabsWorkspace).notifier)
        .put(
          const .terminal('three'),
          side: .right,
          items: {for (final tab in client.tabs) .terminal(tab.id)},
        );
    await _settle(tester);
    expect(_strips(tester), [
      ['one', 'two', 'three'],
    ]);
    expect(_active(tester), ['three']);
    expect(find.byTooltip('Scroll Tabs Right'), findsNothing);
    // Only the open tab can be closed with one tap.
    expect(find.byIcon(LucideIcons.x), findsOneWidget);

    await tester.tap(find.text('one'));
    await _settle(tester);
    expect(_active(tester), ['one']);
    await tester.tap(find.text('Esc'));
    await tester.tap(find.text('↑'));
    await _settle(tester);
    expect(client.written, ['\x1b', '\x1b[A']);

    await tester.longPress(find.text('two'));
    await _settle(tester);
    expect(find.text('Close Others'), findsOneWidget);
    expect(find.text('Split Right'), findsNothing);
    expect(tester.takeException(), isNull);
  });
}
