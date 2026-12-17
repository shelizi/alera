import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_terminal_line_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_terminal_portable_checkpoint.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_accessory_layout_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_session_controller.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_lazy_terminal.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_snapshot_decoder.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/xterm.dart';

import 'support/fake_terminal_client.dart';
import 'support/memory_accessory_layout_repository.dart';
import 'support/portable_terminal_checkpoint_fixture.dart';

const _workspace = WorkspaceSummary(
  id: 'workspace-1',
  projectId: 'project-1',
  name: 'Workspace',
  path: '/repo',
);

Future<void> _mount(WidgetTester tester, FakeTerminalClient client) async {
  tester.view.physicalSize = const Size(480, 720);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(client.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        terminalClientProvider('host-1').overrideWith((ref) async => client),
        workspaceClientProvider('host-1').overrideWith((ref) async => client),
        terminalSnapshotDecoderProvider.overrideWithValue(
          (bytes, end) async => decodeTerminalSnapshotPrefix(bytes, end),
        ),
        accessoryLayoutRepositoryProvider.overrideWithValue(
          MemoryAccessoryLayoutRepository(),
        ),
      ],
      child: MaterialApp(
        theme: buildAleraMobileDarkTheme(),
        home: const WorkspaceTabsScreen(
          hostId: 'host-1',
          initialTabId: 'a',
          workspace: _workspace,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Terminal _visible(WidgetTester tester) =>
    tester.widget<TerminalView>(find.byType(TerminalView)).terminal;

Future<void> _select(WidgetTester tester, String id) async {
  final chip = find.byKey(ValueKey('workspace-tab-chip-$id'));
  await tester.scrollUntilVisible(
    chip,
    80,
    scrollable: find.descendant(
      of: find.byType(AppBar),
      matching: find.byWidgetPredicate(
        (widget) => widget is Scrollable && widget.axis == Axis.horizontal,
      ),
    ),
  );
  await tester.tap(chip);
  await tester.pump();
}

void _prepareLine(FakeTerminalClient client, String id) {
  final earlier = ascii.encode(
    List.generate(500, (i) => 'old-$id-$i\r\n').join(),
  );
  final latest = ascii.encode(
    List.generate(300, (i) => 'new-$id-$i\r\n').join(),
  );
  final window = <String, Object?>{
    'instanceId': 3,
    'startCursor': 0,
    'beforeCursor': earlier.length,
    'endCursor': earlier.length + latest.length,
    'cols': 80,
    'rows': 24,
  };
  client
    ..attachmentPortableHistory = null
    ..attachmentSnapshot = latest
    ..attachmentSnapshotCols = 80
    ..attachmentSnapshotRows = 24
    ..attachmentLineHistory = MobileTerminalLineHistory.fromReply(
      window,
      snapshot: latest,
      cols: 80,
      rows: 24,
      read: (identity, before) async => {
        'window': window,
        'encoding': 'isolatedLinesV1',
        'startCursor': 0,
        'endCursor': before,
        'rowCount': 500,
        'hasEarlier': false,
        'dataBase64': base64.encode(earlier),
      },
    );
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  testWidgets('desktop reclaim evicts a hidden view without navigating away', (
    tester,
  ) async {
    final client = FakeTerminalClient()
      ..tabs = [fakeTab(id: 'a', title: 'A'), fakeTab(id: 'b', title: 'B')];
    _prepareLine(client, 'a');
    await _mount(tester, client);
    final a = _visible(tester);
    _prepareLine(client, 'b');
    await _select(tester, 'b');
    await tester.pumpAndSettle();
    final b = _visible(tester);
    client.emitDriverChanged('session-a', 'desktop');
    await tester.pumpAndSettle();
    expect(find.byType(WorkspaceTabsScreen), findsOneWidget);
    expect(_visible(tester), same(b));
    expect(client.calls, contains('detach session-a'));
    expect(client.attachments.map((entry) => entry.tabId), ['a', 'b']);
    _prepareLine(client, 'a');
    await _select(tester, 'a');
    await tester.pumpAndSettle();
    expect(_visible(tester), isNot(same(a)));
    expect(client.attachments.map((entry) => entry.tabId), ['a', 'b', 'a']);
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpAndSettle();
  });

  testWidgets(
    'portable A B A reuses the live parser without waiting for attach',
    (tester) async {
      final client = FakeTerminalClient()
        ..tabs = [fakeTab(id: 'a', title: 'A'), fakeTab(id: 'b', title: 'B')];
      final fixtures = {
        'a': PortableCheckpointFixture(),
        'b': PortableCheckpointFixture(),
      };
      for (final fixture in fixtures.values) {
        addTearDown(fixture.dispose);
      }
      Future<void> prepare(String id) async {
        final fixture = fixtures[id]!;
        client
          ..attachmentSnapshot = ascii.encode('new')
          ..attachmentSnapshotCols = 80
          ..attachmentSnapshotRows = 24
          ..attachmentPortableHistory = (await tester.runAsync(
            () => MobileTerminalPortableHistory.open(
              fixture.envelope,
              cols: 80,
              rows: 24,
              outputCursor: fixture.outputCursor + 3,
              deltaBytes: 3,
              read: (window, before) async => fixture.page(before),
            ),
          ))!;
      }

      await prepare('a');
      await _mount(tester, client);
      final a = _visible(tester);
      expect(a, isA<MobileLazyTerminal>());
      expect(a.buffer.getText(), contains('workingnew'));
      final container = ProviderScope.containerOf(
        tester.element(find.byType(WorkspaceTabsScreen)),
      );
      final aController = container.read(
        terminalSessionControllerProvider('host-1', 'a').notifier,
      );
      final originalRevision = aController.inputAttachmentRevision!;
      await prepare('b');
      await _select(tester, 'b');
      await tester.pumpAndSettle();
      final b = _visible(tester);
      expect(b, isNot(same(a)));
      expect(client.attachments.map((item) => item.tabId), ['a', 'b']);
      expect(aController.inputAttachmentRevision, isNull);
      expect(client.calls, isNot(contains('detach session-a')));
      final calls = client.calls.length;
      await expectLater(
        aController.writeShortcut([65], revision: originalRevision),
        throwsStateError,
      );
      await aController.resize(24, 12);
      expect(client.calls.length, calls);
      client.emitOutput('session-a', ascii.encode('hidden-live'));
      await tester.pump(const Duration(milliseconds: 100));
      await tester.pumpAndSettle();
      expect(a.buffer.getText(), contains('hidden-live'));

      // Deliberately block every new attach. Warm navigation must not depend on
      // a round trip, or replace its parser with an empty loading surface.
      final gate = Completer<void>();
      client.attachCompletion = gate.future;
      try {
        await _select(tester, 'a');
        await tester.pump(const Duration(milliseconds: 200));
        expect(_visible(tester), same(a));
        expect(find.text('Starting terminal'), findsNothing);
        expect(client.attachments.length, 2);
        expect(aController.inputAttachmentRevision, isNotNull);
        expect(aController.inputAttachmentRevision, isNot(originalRevision));
        await expectLater(
          aController.writeShortcut([65], revision: originalRevision),
          throwsStateError,
        );
        await _select(tester, 'b');
        await tester.pump(const Duration(milliseconds: 200));
        expect(_visible(tester), same(b));
        expect(client.attachments.length, 2);
        expect(fixtures.values.fold<int>(0, (sum, f) => sum + f.requests), 0);
        expect(client.writes, isEmpty);
      } finally {
        gate.complete();
        client.attachCompletion = null;
      }
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pumpAndSettle();
      expect(
        client.calls,
        containsAll(['detach session-a', 'detach session-b']),
      );
    },
  );

  testWidgets(
    'line history retains loaded rows and evicts the oldest warm PTY',
    (tester) async {
      final client = FakeTerminalClient()
        ..tabs = [
          for (final id in ['a', 'b', 'c', 'd', 'e', 'f'])
            fakeTab(id: id, title: id.toUpperCase()),
        ];
      _prepareLine(client, 'a');
      await _mount(tester, client);
      final a = _visible(tester);
      final view = tester.widget<TerminalView>(find.byType(TerminalView));
      final scroll = view.scrollController!;
      final render = tester
          .state<TerminalViewState>(find.byType(TerminalView))
          .renderTerminal;
      scroll.jumpTo(render.lineHeight * 10);
      await tester.pumpAndSettle();
      expect(a.buffer.getText(), contains('old-a-0'));
      final previousOffset = scroll.offset;

      _prepareLine(client, 'b');
      await _select(tester, 'b');
      await tester.pumpAndSettle();
      final b = _visible(tester);
      await _select(tester, 'a');
      await tester.pumpAndSettle();
      expect(_visible(tester), same(a));
      expect(a.buffer.getText(), contains('old-a-0'));
      expect(scroll.offset, closeTo(previousOffset, 1));
      expect(client.attachments.length, 2);

      _prepareLine(client, 'c');
      await _select(tester, 'c');
      await tester.pumpAndSettle();
      await _select(tester, 'a');
      await tester.pumpAndSettle();
      expect(_visible(tester), same(a));
      expect(client.calls, isNot(contains('detach session-a')));
      expect(client.calls, isNot(contains('detach session-b')));
      for (final id in ['d', 'e', 'f']) {
        _prepareLine(client, id);
        await _select(tester, id);
        await tester.pumpAndSettle();
      }
      expect(client.calls, contains('detach session-b'));
      expect(client.calls, isNot(contains('detach session-a')));
      _prepareLine(client, 'b');
      await _select(tester, 'b');
      await tester.pumpAndSettle();
      expect(_visible(tester), isNot(same(b)));
      expect(
        client.attachments.map((item) => item.tabId),
        containsAllInOrder(['a', 'b', 'c', 'd', 'e', 'f', 'b']),
      );
      // b was the oldest hidden parser. Reopening it drops c, not a.
      expect(client.calls, contains('detach session-c'));
      expect(client.calls, isNot(contains('detach session-a')));
      tester.binding.handleMemoryPressure();
      await tester.pumpAndSettle();
      expect(client.calls, contains('detach session-a'));
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pumpAndSettle();
    },
  );

  testWidgets('recent snapshot tabs stay mounted without a new attach', (
    tester,
  ) async {
    final client = FakeTerminalClient()
      ..tabs = [
        for (final id in ['a', 'b', 'c'])
          fakeTab(id: id, title: id.toUpperCase()),
      ];
    void prepare(String id) {
      client
        ..attachmentPortableHistory = null
        ..attachmentLineHistory = null
        ..attachmentSnapshot = ascii.encode('screen-$id\r\n')
        ..attachmentSnapshotCols = 40
        ..attachmentSnapshotRows = 12;
    }

    prepare('a');
    await _mount(tester, client);
    final a = _visible(tester);
    expect(a.buffer.getText(), contains('screen-a'));
    prepare('b');
    await _select(tester, 'b');
    await tester.pumpAndSettle();
    final b = _visible(tester);
    expect(b, isNot(same(a)));
    prepare('c');
    await _select(tester, 'c');
    await tester.pumpAndSettle();
    final attachments = client.attachments.length;
    await _select(tester, 'a');
    await tester.pumpAndSettle();
    expect(_visible(tester), same(a));
    expect(a.buffer.getText(), contains('screen-a'));
    expect(client.calls, isNot(contains('detach session-a')));
    expect(client.calls, isNot(contains('detach session-b')));
    await _select(tester, 'b');
    await tester.pumpAndSettle();
    expect(_visible(tester), same(b));
    expect(client.attachments.length, attachments);
    final gate = Completer<void>();
    client.attachCompletion = gate.future;
    try {
      await _select(tester, 'a');
      await tester.pump(const Duration(milliseconds: 200));
      expect(_visible(tester), same(a));
      expect(find.text('Starting terminal'), findsNothing);
      expect(client.attachments.length, attachments);
    } finally {
      gate.complete();
      client.attachCompletion = null;
    }
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpAndSettle();
  });

  testWidgets('a replaced host rebinds recent tabs without starting over', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(480, 720);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final first = FakeTerminalClient()
      ..tabs = [fakeTab(id: 'a', title: 'A'), fakeTab(id: 'b', title: 'B')];
    final second = FakeTerminalClient()
      ..tabs = [fakeTab(id: 'a', title: 'A'), fakeTab(id: 'b', title: 'B')];
    addTearDown(first.dispose);
    addTearDown(second.dispose);
    final current = <FakeTerminalClient>[first];
    void prepare(FakeTerminalClient client, List<int> snapshot) {
      client
        ..attachmentPortableHistory = null
        ..attachmentLineHistory = null
        ..attachmentSnapshot = snapshot
        ..attachmentSnapshotCols = 40
        ..attachmentSnapshotRows = 12;
    }

    final prefix = ascii.encode('screen\r\n');
    prepare(first, prefix);
    final container = ProviderContainer(
      overrides: [
        terminalClientProvider('host-1')
            .overrideWith((ref) async => current.single),
        workspaceClientProvider('host-1')
            .overrideWith((ref) async => current.single),
        terminalSnapshotDecoderProvider.overrideWithValue(
          (bytes, end) async => decodeTerminalSnapshotPrefix(bytes, end),
        ),
        accessoryLayoutRepositoryProvider.overrideWithValue(
          MemoryAccessoryLayoutRepository(),
        ),
      ],
    );
    addTearDown(container.dispose);
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: MaterialApp(
          theme: buildAleraMobileDarkTheme(),
          home: const WorkspaceTabsScreen(
            hostId: 'host-1',
            initialTabId: 'a',
            workspace: _workspace,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final a = _visible(tester);
    prepare(first, prefix);
    await _select(tester, 'b');
    await tester.pumpAndSettle();
    final b = _visible(tester);
    expect(b, isNot(same(a)));

    prepare(second, ascii.encode('screen\r\nmore\r\n'));
    current[0] = second;
    container.invalidate(terminalClientProvider('host-1'));
    container.invalidate(workspaceClientProvider('host-1'));
    await tester.pump();
    expect(find.text('Starting terminal'), findsNothing);
    await tester.pumpAndSettle();
    expect(find.text('Starting terminal'), findsNothing);
    expect(
      tester
          .widgetList<TerminalView>(
            find.byType(TerminalView, skipOffstage: false),
          )
          .map((view) => view.terminal),
      containsAll([same(a), same(b)]),
    );
    expect(
      second.attachments.map((entry) => entry.tabId),
      containsAll(['a', 'b']),
    );
    await _select(tester, 'a');
    await tester.pumpAndSettle();
    expect(_visible(tester), same(a));
    expect(a.buffer.getText(), contains('more'));
    expect(find.text('Starting terminal'), findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpAndSettle();
  });
}
