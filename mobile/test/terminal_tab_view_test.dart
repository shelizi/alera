import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_terminal_line_history.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_terminal_portable_checkpoint.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_session_controller.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_tab_view.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_snapshot_decoder.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_terminal_restore_worker.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_lazy_terminal.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_replay_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_accessory_layout_controller.dart';
import 'package:xterm2/xterm.dart';

import 'support/fake_terminal_client.dart';
import 'support/memory_accessory_layout_repository.dart';
import 'support/portable_terminal_checkpoint_fixture.dart';

part 'terminal_tab_view_clipboard_cases.dart';

void main() {
  test('large snapshot decodes in the real worker', () async {
    final text = 'terminal \u4e2d\u6587 \u{1f600}\n' * 10000;
    final bytes = utf8.encode(text);
    expect(await decodeTerminalSnapshotInWorker(bytes, bytes.length), text);
  });

  _registerTerminalClipboardSecurityTests();
  testWidgets(
    'two large tabs reuse the same parser on second and third visits',
    (tester) async {
      tester.view.physicalSize = const Size(480, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final client = FakeTerminalClient()
        ..tabs = [fakeTab(id: 'a', title: 'A'), fakeTab(id: 'b', title: 'B')];
      final cache = MobileTerminalReplayCache();
      final selected = ValueNotifier<String?>('a');
      addTearDown(client.dispose);
      addTearDown(cache.dispose);
      addTearDown(selected.dispose);
      var coldParses = 0;
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            terminalClientProvider('host-1')
                .overrideWith((ref) async => client),
            workspaceClientProvider('host-1')
                .overrideWith((ref) async => client),
            terminalSnapshotDecoderProvider.overrideWithValue(
              (bytes, end) async => decodeTerminalSnapshotPrefix(bytes, end),
            ),
            mobileTerminalRestoreWorkerProvider.overrideWithValue((
              prefix,
              cols,
              rows,
            ) async {
              coldParses++;
              final terminal = MobileLazyTerminal()
                ..resize(cols, rows)
                ..write(utf8.decode(prefix, allowMalformed: true))
                ..verifyReplayPrefix(prefix)
                ..deferHistory();
              return terminal;
            }),
            accessoryLayoutRepositoryProvider.overrideWithValue(
              MemoryAccessoryLayoutRepository(),
            ),
          ],
          child: Consumer(
            builder: (context, ref, _) {
              ref.watch(terminalClientProvider('host-1'));
              return MaterialApp(
                home: Scaffold(
                  body: ValueListenableBuilder<String?>(
                    valueListenable: selected,
                    builder: (context, id, _) => id == null
                        ? const SizedBox.shrink()
                        : TerminalTabView(
                            key: ValueKey(id),
                            hostId: 'host-1',
                            workspaceId: 'workspace-1',
                            tabId: id,
                            replayCache: cache,
                            replayCacheKey: id,
                          ),
                  ),
                ),
              );
            },
          ),
        ),
      );
      await tester.pumpAndSettle();
      client.attachmentSnapshotCols = _terminalOf(tester).viewWidth;
      client.attachmentSnapshotRows = _terminalOf(tester).viewHeight;
      selected.value = null;
      await tester.pumpAndSettle();
      final histories = {
        for (final id in ['a', 'b'])
          id:
              '\x1b]0;terminal $id\x07\x1b[6n\x1b[?2026h'
              '${List.generate(10000, (i) => '$id-$i ${'x' * 54}\r\n').join()}'
              '\x1b[?2026l',
      };
      Future<Terminal> open(String id, String suffix) async {
        client.attachmentSnapshot = utf8.encode(histories[id]! + suffix);
        selected.value = id;
        await tester.pump();
        await _drainRestore(tester);
        await tester.pumpAndSettle();
        return _terminalOf(tester);
      }

      Future<void> leave() async {
        selected.value = null;
        await tester.pumpAndSettle();
      }

      final firstA = await open('a', '');
      expect(firstA, isA<MobileLazyTerminal>());
      expect((firstA as MobileLazyTerminal).deferredRows, greaterThan(5000));
      const live = '\x1b]2;running\x07\x1b[?2026hLIVE\x1b[?2026l\r\n';
      histories['a'] = histories['a']! + live;
      client.emitOutput('session-a', utf8.encode(live));
      await tester.pump(const Duration(milliseconds: 50));
      await tester.pumpAndSettle();
      expect(firstA.buffer.getText(), contains('LIVE'));
      await leave();
      expect(cache.length, 1);
      // Archived rows must contribute to the detached memory budget.
      expect(cache.retainedCellUnits, greaterThan(200000));
      final firstB = await open('b', '');
      await leave();
      expect(cache.length, 2);
      expect(coldParses, 2);
      for (var visit = 1; visit <= 2; visit++) {
        final suffix = '\x1b[6nnew output\r\n' * visit;
        expect(await open('a', suffix), same(firstA));
        expect(firstA.buffer.getText(), contains('new output'));
        await leave();
        expect(await open('b', suffix), same(firstB));
        await leave();
      }
      expect(coldParses, 2);
      cache.clear();
      expect(client.writes, isEmpty);
      expect(cache.retainedCellUnits, 0);
      expect(await open('a', '\x1b[6nnew output\r\n' * 2), isNot(same(firstA)));
      expect(coldParses, 3);
      await leave();
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
  testWidgets(
    'Refresh control remounts the view and preserves terminal state',
    (tester) async {
      final client = FakeTerminalClient()
        ..tabs = <WorkspaceTabSummary>[
          fakeTab(id: 'tab-1', title: 'Terminal 1'),
        ];
      await _pumpTab(tester, client);
      final before = _terminalOf(tester);
      final viewStateBefore = tester.state<TerminalViewState>(
        find.byType(TerminalView),
      );
      final viewBefore = tester.widget<TerminalView>(find.byType(TerminalView));
      final controller = viewBefore.controller!;
      final scrollController = viewBefore.scrollController!;
      final focusNode = viewBefore.focusNode!;
      controller.setSelection(
        before.buffer.createAnchor(0, 0),
        before.buffer.createAnchor(1, 0),
      );
      focusNode.requestFocus();
      await tester.pump();
      final callsBefore = List<String>.of(client.calls);
      final terminalRect = tester.getRect(find.byType(TerminalView));
      final refreshRect = tester.getRect(find.byTooltip('Refresh Terminal'));
      expect(
        refreshRect.top,
        closeTo(terminalRect.top + AleraTokens.spaceXs, 0.01),
      );
      expect(
        refreshRect.right,
        closeTo(terminalRect.right - AleraTokens.spaceXs, 0.01),
      );

      await tester.tap(find.byTooltip('Refresh Terminal'));
      await tester.pump();

      expect(find.byTooltip('Refreshing Terminal'), findsOneWidget);
      expect(
        tester.state<TerminalViewState>(find.byType(TerminalView)),
        isNot(same(viewStateBefore)),
      );

      await tester.pumpAndSettle();

      expect(_terminalOf(tester), same(before));
      final viewAfter = tester.widget<TerminalView>(find.byType(TerminalView));
      expect(viewAfter.controller, same(controller));
      expect(viewAfter.scrollController, same(scrollController));
      expect(viewAfter.focusNode, same(focusNode));
      expect(controller.selection, isNotNull);
      expect(focusNode.hasFocus, isTrue);
      expect(client.calls, callsBefore);
      expect(client.writes, isEmpty);
      expect(client.calls, isNot(contains('restart tab-1')));
      expect(find.byTooltip('Refresh Terminal'), findsOneWidget);
    },
  );

  testWidgets('Refresh control is safe after the connection is lost', (
    tester,
  ) async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];
    await _pumpTab(tester, client);
    await client.dispose();
    await tester.pumpAndSettle();
    final callsBefore = List<String>.of(client.calls);

    await tester.tap(find.byTooltip('Refresh Terminal'));
    await tester.pump();

    expect(find.text('Terminal unavailable'), findsOneWidget);
    expect(client.calls, callsBefore);
    expect(tester.takeException(), isNull);
  });

  testWidgets('Live output keeps the same emulator', (tester) async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];
    await _pumpTab(tester, client);
    final before = _terminalOf(tester);

    client.emitOutput('session-tab-1', .fromList(utf8.encode('hello')));
    await tester.pumpAndSettle();

    expect(_terminalOf(tester), same(before));
  });

  testWidgets('Raw restore bytes are released after reaching the emulator', (
    tester,
  ) async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..attachmentSnapshot = Uint8List.fromList(utf8.encode('restored'));

    await _pumpTab(tester, client);

    final container = ProviderScope.containerOf(
      tester.element(find.byType(TerminalTabView)),
    );
    final session = container
        .read(terminalSessionControllerProvider('host-1', 'tab-1'))
        .requireValue;
    expect(session.retainedSnapshotBytes, 0);
  });

  testWidgets('Recorded terminal queries do not send stale PTY input', (
    tester,
  ) async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')]
      // An attachment replays old cursor-position queries from PTY history.
      ..attachmentSnapshot = utf8.encode('previous output\x1b[6n');
    await _pumpTab(tester, client);
    expect(
      client.writes,
      isEmpty,
      reason: 'history replay must not answer a stale PTY query',
    );

    // A live cursor-position query still needs its emulator reply.
    client.emitOutput('session-tab-1', .fromList(utf8.encode('\x1b[6n')));
    await tester.pumpAndSettle();
    expect(client.writes, isNotEmpty);
  });

  testWidgets('Restoring a tab holds the view back until its history is in', (
    tester,
  ) async {
    // Shown, this replay reads as the terminal scrolling itself from the top
    // of history down to the live screen every time a tab is opened.
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')]
      // Past the per-frame budget, so the restore spans frames like a real
      // scrollback does rather than landing in the first one.
      ..attachmentSnapshot = utf8.encode('a' * (200 * 1024));
    await _pumpTab(tester, client, settle: false);

    expect(find.text('Restoring terminal'), findsOneWidget);
    expect(find.byType(TerminalView), findsNothing);
    final first = _restoreFraction(tester);

    await tester.pump(const Duration(milliseconds: 50));

    expect(find.text('Restoring terminal'), findsOneWidget);
    expect(_restoreFraction(tester), greaterThan(first));

    await _drainRestore(tester);

    expect(find.byType(TerminalView), findsOneWidget);
    expect(_terminalOf(tester).buffer.lines.length, greaterThan(0));
  });

  testWidgets('Restored history is replayed at the size that produced it', (
    tester,
  ) async {
    // The snapshot is the raw PTY stream, so it only reconstructs its screen
    // at the geometry it was written at. Parsing it at the phone's much
    // narrower width put every absolute cursor move and hard wrap in the wrong
    // column, which is what made the scrollback unreadable while the live
    // screen below it looked fine.
    //
    // Column 180 is past any phone's width, so where TAIL lands says which
    // width parsed it without the test having to know the phone's own.
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..attachmentSnapshot = utf8.encode('\x1b[1;180HTAIL')
      ..attachmentSnapshotCols = 200
      ..attachmentSnapshotRows = 50;

    await _pumpTab(tester, client);

    final terminal = _terminalOf(tester);
    expect(terminal.viewWidth, lessThan(180));
    // Rows are padded back out so the reflowed buffer reads as the one long
    // logical line it is, and the column TAIL sits in survives the wrapping.
    final joined = <String>[
      for (var row = 0; row < terminal.buffer.lines.length; row++)
        terminal.buffer.lines[row].toString().padRight(terminal.viewWidth),
    ].join();
    // Parsed at any narrower width, the cursor move clamps to that width and
    // TAIL lands there instead of at the column the host wrote it at.
    expect(joined.indexOf('TAIL'), 179);
    // The phone's own size is claimed once, and only once it is real.
    expect(
      client.calls.where((call) => call.startsWith('resize ')),
      hasLength(1),
    );
  });

  testWidgets('Restored history survives the resize with the cursor hidden', (
    tester,
  ) async {
    // An agent TUI leaves the cursor hidden for as long as it runs, and the
    // emulator reads that as a full-screen program that will redraw itself: it
    // truncates every line to the new width instead of reflowing. True of the
    // live screen, false of the history above it, which nothing redraws.
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..attachmentSnapshot = utf8.encode('\x1b[?25l\x1b[1;180HTAIL')
      ..attachmentSnapshotCols = 200
      ..attachmentSnapshotRows = 50;

    await _pumpTab(tester, client);

    final terminal = _terminalOf(tester);
    final joined = <String>[
      for (var row = 0; row < terminal.buffer.lines.length; row++)
        terminal.buffer.lines[row].toString().padRight(terminal.viewWidth),
    ].join();
    expect(joined.indexOf('TAIL'), 179);
  });

  testWidgets('Restored history is kept past what fits at the host width', (
    tester,
  ) async {
    // Reflowing to the phone's width turns one host line into several, so a
    // budget sized for the host width keeps a fraction of the history it was
    // meant to. The scrollback the desktop shows takes roughly four times the
    // lines here, at a quarter of the width.
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..attachmentSnapshot = utf8.encode(
        <String>[for (var line = 0; line < 8000; line++) 'line-$line']
            .join('\r\n'),
      )
      ..attachmentSnapshotCols = 200
      ..attachmentSnapshotRows = 50;

    await _pumpTab(tester, client, settle: false);
    await _drainRestore(tester);

    final terminal = _terminalOf(tester);
    final first = terminal.buffer.lines[0].toString().trim();
    expect(first, 'line-0', reason: 'the oldest line was dropped');
  });

  testWidgets('A host that states no snapshot size replays as it always did', (
    tester,
  ) async {
    // Older hosts omit the field, and an attach against one has to keep
    // working rather than resize the emulator to nothing.
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..attachmentSnapshot = utf8.encode('restored');

    await _pumpTab(tester, client);

    expect(_terminalOf(tester).buffer.lines[0].toString(), 'restored');
  });

  testWidgets('A tab with no history to restore is never covered', (
    tester,
  ) async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];

    await _pumpTab(tester, client, settle: false);

    expect(find.text('Restoring terminal'), findsNothing);
  });

  testWidgets('The first attach claims no viewport until one is measured', (
    tester,
  ) async {
    // The host resizes the live PTY to whatever viewport a phone claims, so a
    // placeholder here resized the session to 80x24 and then again to the real
    // size a layout later, redrawing a full-screen agent at both.
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];

    await _pumpTab(tester, client);

    expect(client.attachments.single.cols, isNull);
    expect(client.attachments.single.rows, isNull);
    // The measured size still reaches the host, just once and only when real.
    final resize = client.calls.firstWhere(
      (call) => call.startsWith('resize '),
    );
    expect(resize, isNot(endsWith(' 80 24')));
  });

  testWidgets('Paste quick action writes clipboard text without Enter', (
    tester,
  ) async {
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.getData') {
          return <String, Object?>{'text': 'first\nsecond'};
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
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];
    await _pumpTab(tester, client);

    // Paste is an ordinary quick key now, found by its key rather than the
    // tooltip the old fixed rail carried.
    await tester.tap(
      find.byKey(const ValueKey<String>('terminal-accessory-paste')),
    );
    await tester.pumpAndSettle();

    expect(client.writes.single, utf8.encode('first\nsecond'));
    expect(
      client.calls,
      contains('write session-tab-1 12 paste=true enter=false'),
    );
  });

  testWidgets('split UTF-8 survives snapshot and live byte boundaries', (
    tester,
  ) async {
    final bytes = utf8.encode('ABC中文😀DEF');
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..attachmentSnapshot = bytes.sublist(0, 4);
    await _pumpTab(tester, client);
    for (final byte in bytes.skip(4)) {
      client.emitOutput('session-tab-1', .fromList([byte]));
    }
    await tester.pumpAndSettle();
    await tester.pump(const Duration(milliseconds: 50));
    final text = _terminalOf(tester).buffer.getText();
    expect(text, contains('ABC中文😀DEF'));
    expect(text, isNot(contains('�')));
    expect(tester.takeException(), isNull);
  });

  testWidgets('worker preserves split UTF-8 and live query order', (
    tester,
  ) async {
    final decoded = Completer<String>();
    final history = '${'a' * (70 * 1024)}\r\nOLD\x1b[6n';
    final scalar = utf8.encode('😀');
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..attachmentSnapshot = [...utf8.encode(history), ...scalar.take(2)];
    var calls = 0;
    String? expectedPrefix;
    final directions = <int>[];
    await _pumpTab(
      tester,
      client,
      settle: false,
      decodeSnapshot: (bytes, end) {
        calls++;
        expectedPrefix = decodeTerminalSnapshotPrefix(bytes, end);
        return decoded.future;
      },
      onSwipeTab: directions.add,
    );
    expect(calls, 1);
    expect(find.text('Restoring terminal'), findsOneWidget);
    expect(find.byType(TerminalView), findsNothing);
    client.emitOutput(
      'session-tab-1',
      Uint8List.fromList([...scalar.skip(2), ...utf8.encode('LIVE\x1b[6n')]),
    );
    await tester.pump();
    expect(client.writes, isEmpty);
    // A large history must not trap the user on the loading screen.
    await tester.timedDrag(
      find.text('Restoring terminal'),
      const Offset(-140, 0),
      const Duration(milliseconds: 400),
    );
    expect(directions, [1]);
    expect(find.byType(TerminalView), findsNothing);
    decoded.complete(expectedPrefix!);
    await _drainRestore(tester);
    await tester.pump(const Duration(milliseconds: 50));
    await tester.pumpAndSettle();
    final text = _terminalOf(tester).buffer.getText();
    expect(text, contains('OLD😀LIVE'));
    expect(text, isNot(contains('�')));
    expect(client.writes, hasLength(1));
  });

  testWidgets(
    'large restore adopts worker parser and preserves live UTF-8 order',
    (tester) async {
      final parsed = Completer<Terminal>();
      final scalar = utf8.encode('😀');
      final client = FakeTerminalClient()
        ..tabs = <WorkspaceTabSummary>[
          fakeTab(id: 'tab-1', title: 'Terminal 1'),
        ]
        ..attachmentSnapshotCols = 80
        ..attachmentSnapshotRows = 24
        ..attachmentSnapshot = [
          ...utf8.encode('${'a' * (520 * 1024)}\r\nOLD\x1b[6n'),
          ...scalar.take(2),
        ];
      Terminal? result;
      var calls = 0;
      await _pumpTab(
        tester,
        client,
        settle: false,
        decodeSnapshot: (_, _) =>
            throw StateError('must not replay worker prefix'),
        restoreWorker: (prefix, cols, rows) {
          calls++;
          result =
              Terminal(
                  maxLines: 40000,
                  preserveOrphanCombiningMarks: true,
                  reflowWithHiddenCursor: true,
                )
                ..resize(cols, rows)
                ..write(utf8.decode(prefix, allowMalformed: true));
          return parsed.future;
        },
      );
      expect(calls, 1);
      expect(find.text('Restoring terminal'), findsOneWidget);
      client.emitOutput(
        'session-tab-1',
        Uint8List.fromList([...scalar.skip(2), ...utf8.encode('LIVE\x1b[6n')]),
      );
      await tester.pump();
      expect(client.writes, isEmpty);
      parsed.complete(result!);
      await _drainRestore(tester);
      await tester.pump(const Duration(milliseconds: 50));
      await tester.pumpAndSettle();
      expect(_terminalOf(tester), same(result));
      final text = _terminalOf(tester).buffer.getText();
      expect(text, contains('OLD😀LIVE'));
      expect(text, isNot(contains('�')));
      expect(client.writes, hasLength(1));
    },
  );

  testWidgets(
    'large live terminal loads previous history at top without losing anchor',
    (tester) async {
      final text = List.generate(9500, (i) => 'row-$i ${'x' * 54}\r\n').join();
      final client = FakeTerminalClient()
        ..tabs = <WorkspaceTabSummary>[
          fakeTab(id: 'tab-1', title: 'Terminal 1'),
        ]
        ..attachmentSnapshotCols = 80
        ..attachmentSnapshotRows = 24
        ..attachmentSnapshot = utf8.encode(text);
      await _pumpTab(
        tester,
        client,
        settle: false,
        restoreWorker: (prefix, cols, rows) async => MobileLazyTerminal()
          ..resize(cols, rows)
          ..write(utf8.decode(prefix, allowMalformed: true))
          ..deferHistory(),
      );
      await _drainRestore(tester);
      final terminal = _terminalOf(tester) as MobileLazyTerminal;
      final view = tester.widget<TerminalView>(find.byType(TerminalView));
      final scroll = view.scrollController!;
      final render = tester
          .state<TerminalViewState>(find.byType(TerminalView))
          .renderTerminal;
      final previousDeferred = terminal.deferredRows;
      expect(previousDeferred, greaterThan(5000));
      final anchor = terminal.buffer.lines[10];
      scroll.jumpTo(render.lineHeight * 10);
      await tester.pumpAndSettle();
      expect(terminal.deferredRows, lessThan(previousDeferred));
      expect(anchor.attached, isTrue);
      expect(anchor.index, greaterThan(10));
      expect(scroll.offset / render.lineHeight, closeTo(anchor.index, 0.2));
      client.emitOutput('session-tab-1', utf8.encode('LIVE'));
      await tester.pump(const Duration(milliseconds: 50));
      await tester.pumpAndSettle();
      expect(_terminalOf(tester), same(terminal));
      expect(terminal.buffer.getText(), contains('LIVE'));
    },
  );

  testWidgets('remote line checkpoint paints before requesting older history', (
    tester,
  ) async {
    final old = List.generate(500, (i) => 'older-$i\r\n').join();
    final latest = List.generate(300, (i) => 'newest-$i\r\n').join();
    final gate = Completer<void>();
    var requests = 0;
    final window = <String, Object?>{
      'instanceId': 3,
      'startCursor': 0,
      'beforeCursor': old.length,
      'endCursor': old.length + latest.length,
      'cols': 80,
      'rows': 24,
    };
    final history = MobileTerminalLineHistory.fromReply(
      window,
      snapshot: ascii.encode(latest),
      cols: 80,
      rows: 24,
      read: (identity, before) async {
        requests++;
        await gate.future;
        return {
          'window': window,
          'encoding': 'isolatedLinesV1',
          'startCursor': 0,
          'endCursor': before,
          'rowCount': 500,
          'hasEarlier': false,
          'dataBase64': base64.encode(ascii.encode(old)),
        };
      },
    );
    final client = FakeTerminalClient()
      ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..attachmentSnapshot = ascii.encode(latest)
      ..attachmentSnapshotCols = 80
      ..attachmentSnapshotRows = 24
      ..attachmentLineHistory = history;
    await _pumpTab(tester, client, settle: false);
    await _drainRestore(tester);
    final terminal = _terminalOf(tester) as MobileLazyTerminal;
    expect(terminal.hasRemoteHistory, isTrue);
    expect(terminal.buffer.getText(), contains('newest-299'));
    expect(terminal.buffer.getText(), isNot(contains('older-')));
    expect(requests, 0);
    final view = tester.widget<TerminalView>(find.byType(TerminalView));
    final scroll = view.scrollController!;
    final render = tester
        .state<TerminalViewState>(find.byType(TerminalView))
        .renderTerminal;
    final anchor = terminal.buffer.lines[10];
    scroll.jumpTo(render.lineHeight * 10);
    await tester.pumpAndSettle();
    expect(requests, 1);
    expect(anchor.index, 10);
    gate.complete();
    await tester.pumpAndSettle();
    expect(terminal.hasRemoteHistory, isFalse);
    expect(terminal.buffer.getText(), contains('older-0'));
    expect(anchor.index, 510);
    expect(scroll.offset / render.lineHeight, closeTo(anchor.index, 0.2));
    client.emitOutput('session-tab-1', ascii.encode('LIVE'));
    await tester.pump(const Duration(milliseconds: 50));
    await tester.pumpAndSettle();
    expect(_terminalOf(tester), same(terminal));
    expect(terminal.buffer.getText(), contains('LIVE'));
  });

  testWidgets(
    'portable checkpoint mounts live alternate screen before older pages',
    (tester) async {
      final fixture = PortableCheckpointFixture();
      addTearDown(fixture.dispose);
      final history = (await tester.runAsync(
        () => MobileTerminalPortableHistory.open(
          fixture.envelope,
          cols: 80,
          rows: 24,
          outputCursor: fixture.outputCursor + 3,
          deltaBytes: 3,
          read: (id, before) async => fixture.page(before),
        ),
      ))!;
      final client = FakeTerminalClient()
        ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal 1')]
        ..attachmentSnapshot = ascii.encode('new')
        ..attachmentSnapshotCols = 80
        ..attachmentSnapshotRows = 24
        ..attachmentPortableHistory = history;
      await _pumpTab(tester, client, settle: false);
      await _drainRestore(tester);
      final terminal = _terminalOf(tester) as MobileLazyTerminal;
      expect(terminal.isUsingAltBuffer, isTrue);
      expect(terminal.hasRemoteHistory, isTrue);
      expect(terminal.buffer.getText(), contains('workingnew'));
      expect(fixture.requests, 0);
      client.emitOutput('session-tab-1', ascii.encode('LIVE'));
      await tester.pump(const Duration(milliseconds: 50));
      await tester.pumpAndSettle();
      expect(_terminalOf(tester), same(terminal));
      expect(terminal.buffer.getText(), contains('workingnewLIVE'));
      expect(fixture.requests, 0);
    },
  );

  testWidgets('replacement ignores an obsolete large decode', (tester) async {
    final decoded = Completer<String>();
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..attachmentSnapshot = utf8.encode('old-' * (20 * 1024));
    await _pumpTab(
      tester,
      client,
      settle: false,
      decodeSnapshot: (_, _) => decoded.future,
    );
    expect(find.text('Restoring terminal'), findsOneWidget);
    client.emitOutput(
      'session-tab-1',
      Uint8List.fromList(utf8.encode('replacement 中文')),
      replacesScrollback: true,
    );
    await _drainRestore(tester);
    decoded.complete('OBSOLETE');
    await tester.pumpAndSettle();
    expect(_terminalOf(tester).buffer.getText(), contains('replacement 中文'));
    expect(_terminalOf(tester).buffer.getText(), isNot(contains('OBSOLETE')));
    expect(tester.takeException(), isNull);
  });

  testWidgets('failed worker uses the same local decode as fallback', (
    tester,
  ) async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..attachmentSnapshot = utf8.encode(
        '${'a' * (70 * 1024)}\r\nfallback 中文😀',
      );
    await _pumpTab(
      tester,
      client,
      settle: false,
      decodeSnapshot: (_, _) async => throw StateError('worker failed'),
    );
    await _drainRestore(tester);
    expect(_terminalOf(tester).buffer.getText(), contains('fallback 中文😀'));
    expect(tester.takeException(), isNull);
  });

  testWidgets('replacement snapshot resets incomplete old UTF-8 prefix', (
    tester,
  ) async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];
    await _pumpTab(tester, client);
    client.emitOutput('session-tab-1', .fromList([0xe4, 0xb8]));
    await tester.pumpAndSettle();
    client.emitOutput(
      'session-tab-1',
      .fromList(utf8.encode('new 中文')),
      replacesScrollback: true,
    );
    await tester.pumpAndSettle();
    final text = _terminalOf(tester).buffer.getText();
    expect(text, contains('new 中文'));
    expect(text, isNot(contains('�')));
  });

  testWidgets('live PTY query arriving during replay is answered once', (
    tester,
  ) async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..attachmentSnapshot = utf8.encode('old output\x1b[6n');
    await _pumpTab(tester, client);
    client.emitOutput(
      'session-tab-1',
      .fromList(utf8.encode('restored\x1b[6n')),
      replacesScrollback: true,
    );
    client.emitOutput('session-tab-1', .fromList(utf8.encode('\x1b[6n')));
    await tester.pumpAndSettle();
    await tester.pump(const Duration(milliseconds: 50));
    await tester.pumpAndSettle();
    expect(client.writes, hasLength(1));
  });

  testWidgets('A resync snapshot replaces the emulator', (tester) async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];
    await _pumpTab(tester, client);
    final before = _terminalOf(tester);

    // The host could not place this client in the stream any more, so it
    // answered with a snapshot. Appending it would duplicate the scrollback.
    client.emitOutput(
      'session-tab-1',
      .fromList(utf8.encode('restored')),
      replacesScrollback: true,
    );
    await tester.pumpAndSettle();

    expect(_terminalOf(tester), isNot(same(before)));
    final retiredText = before.buffer.getText();
    before.write('must not reach a retired emulator');
    expect(before.buffer.getText(), retiredText);
    final current = _terminalOf(tester);
    await tester.pumpWidget(const SizedBox());
    final closedText = current.buffer.getText();
    current.write('must not reach a closed emulator');
    expect(current.buffer.getText(), closedText);
  });

  testWidgets('A dead connection offers explicit recovery', (tester) async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];
    await _pumpTab(tester, client);
    expect(find.text('Terminal output stopped'), findsNothing);

    await client.dispose();
    await tester.pumpAndSettle();

    expect(find.text('Terminal unavailable'), findsOneWidget);
    expect(find.text('Reconnect'), findsOneWidget);
    expect(find.text('Restart Terminal'), findsOneWidget);
  });

  testWidgets('Restart requires confirmation before replacing the process', (
    tester,
  ) async {
    final client = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')];
    await _pumpTab(tester, client);
    await client.dispose();
    await tester.pumpAndSettle();

    await tester.tap(find.text('Restart Terminal'));
    await tester.pumpAndSettle();

    expect(find.text('Restart Terminal?'), findsOneWidget);
    expect(client.calls, isNot(contains('restart tab-1')));

    await tester.tap(
      find.widgetWithText(FilledButton, 'Restart Terminal').last,
    );
    await tester.pumpAndSettle();

    expect(client.calls, contains('restart tab-1'));
  });

  testWidgets('a replacement socket appends the snapshot suffix in place', (
    tester,
  ) async {
    final first = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..attachmentSnapshot = utf8.encode('hello')
      ..attachmentSnapshotCols = 40
      ..attachmentSnapshotRows = 12;
    final second = FakeTerminalClient()
      ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Terminal 1')]
      ..attachmentSnapshot = utf8.encode('hello!')
      ..attachmentSnapshotCols = 40
      ..attachmentSnapshotRows = 12;
    final cache = MobileTerminalReplayCache();
    var useSecond = false;
    addTearDown(first.dispose);
    addTearDown(second.dispose);
    addTearDown(cache.dispose);
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalClientProvider('host-1')
              .overrideWith((ref) async => useSecond ? second : first),
          workspaceClientProvider('host-1')
              .overrideWith((ref) async => useSecond ? second : first),
          terminalSnapshotDecoderProvider.overrideWithValue(
            (bytes, end) async => decodeTerminalSnapshotPrefix(bytes, end),
          ),
          accessoryLayoutRepositoryProvider.overrideWithValue(
            MemoryAccessoryLayoutRepository(),
          ),
        ],
        child: MaterialApp(
          home: Scaffold(
            body: TerminalTabView(
              hostId: 'host-1',
              workspaceId: 'workspace-1',
              tabId: 'tab-1',
              replayCache: cache,
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final before = _terminalOf(tester);
    expect(before.buffer.getText(), contains('hello'));

    useSecond = true;
    ProviderScope.containerOf(tester.element(find.byType(TerminalTabView)))
        .invalidate(terminalClientProvider('host-1'));
    await tester.pumpAndSettle();

    expect(_terminalOf(tester), same(before));
    expect(before.buffer.getText(), contains('hello!'));
    expect(find.text('Reconnecting terminal'), findsNothing);
    expect(find.text('Terminal unavailable'), findsNothing);
  });

  testWidgets(
    'restored alt-screen SGR mouse snapshot routes touch drag to wheel events',
    (tester) async {
      final client = FakeTerminalClient()
        ..tabs = <WorkspaceTabSummary>[fakeTab(id: 'tab-1', title: 'Grok')]
        ..attachmentSnapshot = utf8.encode(
          '\x1b[?1049h\x1b[?2004h\x1b[?1003h\x1b[?1006h\x1b[HGrok TUI\x1b[K',
        )
        ..attachmentSnapshotCols = 80
        ..attachmentSnapshotRows = 24;
      addTearDown(client.dispose);
      await _pumpTab(tester, client);
      final terminal = _terminalOf(tester);
      expect(terminal.isUsingAltBuffer, isTrue);
      expect(terminal.mouseMode, MouseMode.upDownScrollMove);
      expect(terminal.mouseReportMode, MouseReportMode.sgr);

      client.writes.clear();
      await tester.drag(
        find.byType(TerminalView),
        const Offset(0, 220),
        kind: PointerDeviceKind.touch,
      );
      await tester.pumpAndSettle();
      expect(client.writes.map(utf8.decode).join(), contains('\x1b[<64;'));
    },
  );
}

Terminal _terminalOf(WidgetTester tester) {
  return tester.widget<TerminalView>(find.byType(TerminalView)).terminal;
}

/// Pumps until the restore has drained and the view is back.
///
/// The batcher paces itself with a timer between frames, and while the view is
/// held back nothing else schedules one, so `pumpAndSettle` returns before the
/// timer is due. A real frame loop keeps running regardless.
Future<void> _drainRestore(WidgetTester tester) async {
  for (var frame = 0; frame < 100; frame++) {
    await tester.pump(const Duration(milliseconds: 50));
    if (find.text('Restoring terminal').evaluate().isEmpty) {
      await tester.pumpAndSettle();
      return;
    }
  }
  fail('the restore never drained');
}

double _restoreFraction(WidgetTester tester) {
  return tester
          .widget<LinearProgressIndicator>(find.byType(LinearProgressIndicator))
          .value ??
      0;
}

Future<void> _pumpTab(
  WidgetTester tester,
  FakeTerminalClient client, {
  bool settle = true,
  TerminalSnapshotDecoder? decodeSnapshot,
  MobileTerminalRestoreWorker? restoreWorker,
  ValueChanged<int>? onSwipeTab,
}) async {
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        terminalClientProvider('host-1').overrideWith((ref) async => client),
        workspaceClientProvider('host-1').overrideWith((ref) async => client),
        terminalSnapshotDecoderProvider.overrideWithValue(
          decodeSnapshot ??
              (bytes, end) async => decodeTerminalSnapshotPrefix(bytes, end),
        ),
        if (restoreWorker != null)
          mobileTerminalRestoreWorkerProvider.overrideWithValue(restoreWorker),
        accessoryLayoutRepositoryProvider.overrideWithValue(
          MemoryAccessoryLayoutRepository(),
        ),
      ],
      child: MaterialApp(
        home: Scaffold(
          body: TerminalTabView(
            hostId: 'host-1',
            workspaceId: 'workspace-1',
            tabId: 'tab-1',
            onSwipeTab: onSwipeTab,
          ),
        ),
      ),
    ),
  );
  if (settle) {
    await tester.pumpAndSettle();
    return;
  }
  // Settling would drain the whole restore, which is the state under test.
  for (var frame = 0; frame < 10; frame++) {
    await tester.pump();
    final attached =
        find.byType(TerminalView).evaluate().isNotEmpty ||
        find.text('Restoring terminal').evaluate().isNotEmpty;
    if (attached) {
      return;
    }
  }
  fail('the terminal never attached');
}
