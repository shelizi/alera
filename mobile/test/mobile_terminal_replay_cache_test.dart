import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/terminal_snapshot_bytes.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_replay_safety_scanner.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_snapshot_decoder.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_replay_cache.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/foundation.dart' show debugPrintSynchronously;
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/xterm.dart';

import 'support/fake_terminal_client.dart';

const _replayPadTitles = ['First', 'Second', 'C', 'D', 'E', 'F'];

Future<void> _scrollToChip(WidgetTester tester, String title) async {
  final chip = find.widgetWithText(InputChip, title);
  await tester.scrollUntilVisible(
    chip,
    120,
    scrollable: find.descendant(
      of: find.byType(AppBar),
      matching: find.byWidgetPredicate(
        (widget) => widget is Scrollable && widget.axis == Axis.horizontal,
      ),
    ),
  );
}

Future<void> _selectChip(WidgetTester tester, String title) async {
  await _scrollToChip(tester, title);
  await tester.tap(find.widgetWithText(InputChip, title));
  await tester.pumpAndSettle();
}

Future<void> _tapChip(WidgetTester tester, String title) async {
  await _scrollToChip(tester, title);
  await tester.tap(find.widgetWithText(InputChip, title));
}

/// Visits every other tab so [title] falls out of the warm LRU and the next
/// open takes the detached replay path.
Future<void> _evictTab(
  WidgetTester tester,
  FakeTerminalClient client,
  String title,
) async {
  final saved = client.attachmentSnapshot;
  client.attachmentSnapshot = utf8.encode('pad\r\n');
  for (final pad in _replayPadTitles) {
    if (pad == title) continue;
    await _selectChip(tester, pad);
  }
  client.attachmentSnapshot = saved;
}

void main() {
  test('safe history scanner accepts complete display-local VT operations', () {
    expect(
      MobileTerminalReplayCache.isReplaySafe(
        utf8.encode('中文😀 e\u0301\r\n\t\x1b[1;31mcolor\x1b[0m'),
      ),
      isTrue,
    );
    for (final unsafe in [
      <int>[],
      [0xe4, 0xb8],
      [0xc0, 0x80],
      [0xed, 0xa0, 0x80],
      [0xc2, 0x9b],
      utf8.encode('\x1b[?1049h\x1b[?2026h'),
      utf8.encode('\x1b[?1004h'),
      utf8.encode('\x1b[?3h'),
      utf8.encode('\x1b[?2048h'),
      utf8.encode('\x1b[?1000;1004h'),
      utf8.encode('\x1b[?1049;h'),
      utf8.encode('\x1b[?1049:1h'),
      utf8.encode('\x1b[?1049m'),
      utf8.encode('\x1b[6n'),
      utf8.encode('\x1b[?u'),
      utf8.encode('\x1b[18t'),
      utf8.encode('\x1bPqdata\x1b\\'),
      utf8.encode('\x1b[999999A'),
      utf8.encode('\x1b[>4m'),
      utf8.encode('\x07'),
      utf8.encode('\x1b]52;c;YWJj\x07'),
      utf8.encode('\x1b[31'),
      utf8.encode('\x1b[${'1' * 129}m'),
      Uint8List(MobileTerminalReplayCache.maxSnapshotBytes + 1),
    ]) {
      expect(MobileTerminalReplayCache.isReplaySafe(unsafe), isFalse);
    }
  });

  test(
    'allowlisted TUI sequences and split scalars are tracked across every byte',
    () {
      final text =
          '\x1b[?1049h\x1b[?1002;1006h\x1b[?25l'
          '\x1b[2J\x1b[H\x1b[2;3H\x1b[2;20r\x1b[1 q'
          '\x1b(B\x1b)0\x0eqq\x0f\x1b7\x1b8'
          '\x1b[38:2::255:128:0m中文😀\x1b[0m\x1b[3D\x1b[K';
      final bytes = utf8.encode(text);
      expect(MobileTerminalReplayCache.isReplaySafe(bytes), isTrue);
      final scanner = TerminalReplaySafetyScanner();
      for (final byte in bytes) {
        expect(scanner.add([byte]), isTrue);
      }
      expect(scanner.isComplete, isTrue);
      expect(scanner.add([0x1b]), isTrue);
      expect(scanner.isComplete, isFalse);
      expect(scanner.add(utf8.encode('[?1049;')), isTrue);
      expect(scanner.isComplete, isFalse);
      expect(scanner.add(utf8.encode('1004h')), isFalse);
      expect(scanner.isComplete, isFalse);
      expect(scanner.add(utf8.encode('safe')), isFalse);
    },
  );

  test('cache transfers ownership only on same source, session, geometry and prefix', () {
    final cache = MobileTerminalReplayCache();
    addTearDown(cache.dispose);
    final source = Object();
    MobileTerminalReplayEntry entry(String text) {
      final snapshot = MobileTerminalReplayCache.capture(utf8.encode(text))!;
      return MobileTerminalReplayEntry(
        source: source,
        sessionId: 'session',
        cols: 80,
        rows: 24,
        snapshot: snapshot,
        terminal: Terminal()..write(text),
      );
    }

    MobileTerminalReplayEntry? take({
      Object? from,
      String session = 'session',
      int cols = 80,
      String text = 'history and more',
    }) => cache
        .prepare(
          tabId: 'a',
          source: from ?? source,
          sessionId: session,
          cols: cols,
          rows: 24,
          snapshot: utf8.encode(text),
        )
        .retained;
    for (final rejected in [
      () => take(from: Object()),
      () => take(session: 'other'),
      () => take(cols: 81),
      () => take(text: 'rewritten'),
    ]) {
      expect(cache.put('a', cache.generation, entry('history')), isTrue);
      expect(rejected(), isNull);
      expect(cache.length, 0);
    }
    final original = entry('history');
    expect(cache.put('a', cache.generation, original), isTrue);
    expect(take(), same(original));
    original.terminal.dispose();

    final expired = entry('history');
    final generation = cache.generation;
    cache.clear();
    expect(cache.put('a', generation, expired), isFalse);
    expired.terminal.dispose();
    for (final id in ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i']) {
      expect(cache.put(id, cache.generation, entry('history')), isTrue);
    }
    expect(cache.length, MobileTerminalReplayCache.maxEntries);
    expect(take(), isNull);
  });

  test(
    'parsed LRU keeps small tabs and evicts by aggregate byte and cell budgets',
    () {
      final cache = MobileTerminalReplayCache();
      addTearDown(cache.dispose);
      final source = Object();
      MobileTerminalReplayEntry entry(String text, {int maxLines = 40000}) {
        final terminal = Terminal(maxLines: maxLines)..write(text);
        return MobileTerminalReplayEntry(
          source: source,
          sessionId: 'session',
          cols: terminal.viewWidth,
          rows: terminal.viewHeight,
          snapshot: MobileTerminalReplayCache.capture(utf8.encode(text))!,
          terminal: terminal,
        );
      }

      void put(String id, MobileTerminalReplayEntry value) {
        expect(cache.put(id, cache.generation, value), isTrue);
        expect(
          cache.retainedBytes,
          lessThanOrEqualTo(MobileTerminalReplayCache.maxTotalSnapshotBytes),
        );
        expect(
          cache.retainedCellUnits,
          lessThanOrEqualTo(MobileTerminalReplayCache.maxTotalCellUnits),
        );
      }

      MobileTerminalReplayEntry? take(String id, String text) => cache
          .prepare(
            tabId: id,
            source: source,
            sessionId: 'session',
            cols: 80,
            rows: 24,
            snapshot: utf8.encode(text),
          )
          .retained;
      final small = <String, MobileTerminalReplayEntry>{
        for (final id in ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h'])
          id: entry(id),
      };
      for (final item in small.entries) {
        put(item.key, item.value);
      }
      expect(cache.length, 8);
      expect(cache.retainedBytes, 8);
      final revisited = take('a', 'a');
      expect(revisited, same(small['a']));
      put('a', revisited!);
      put('i', entry('i'));
      expect(take('b', 'b'), isNull);
      final recent = take('a', 'a');
      expect(recent, same(small['a']));
      recent!.terminal.dispose();
      cache.invalidateTabs(['d']);
      expect(take('d', 'd'), isNull);
      final unaffected = take('c', 'c');
      expect(unaffected, same(small['c']));
      unaffected!.terminal.dispose();
      cache.clear();
      expect(cache.retainedBytes, 0);
      expect(cache.retainedCellUnits, 0);

      // A long TUI stream uses little screen storage but a large proof.
      final tui = '\x1b[H\x1b[K' * 65000;
      for (final id in ['a', 'b', 'c']) {
        put(id, entry(tui));
      }
      expect(cache.length, 2);
      expect(cache.retainedBytes, utf8.encode(tui).length * 2);
      expect(take('a', tui), isNull);
      cache.clear();

      // A large reserved ring also consumes memory even when most slots
      // are empty. Choose a capacity that crosses the total budget even
      // on emulators that shrink the alternate buffer to the viewport.
      const scrollback = 'row\r\n';
      put('a', entry(scrollback, maxLines: 300000));
      final cost = cache.retainedCellUnits;
      expect(
        cost,
        greaterThan(MobileTerminalReplayCache.maxTotalCellUnits ~/ 3),
      );
      final expected = MobileTerminalReplayCache.maxTotalCellUnits ~/ cost;
      for (final id in ['b', 'c']) {
        put(id, entry(scrollback, maxLines: 300000));
      }
      expect(cache.length, expected);
      expect(cache.retainedCellUnits, cost * expected);
      expect(take('a', scrollback), isNull);
      cache.clear();
      expect(cache.retainedCellUnits, 0);
    },
  );

  test('proof reuses immutable chunks, compacts, and rejects unsafe or changed bytes', () {
    final cache = MobileTerminalReplayCache();
    addTearDown(cache.dispose);
    final source = Object();
    final raw = Uint8List.fromList(utf8.encode('history 中文😀'));
    final original = Uint8List.fromList(raw);
    var proof = MobileTerminalReplayCache.capture(raw)!;
    final terminal = Terminal()..write(utf8.decode(raw));
    addTearDown(terminal.dispose);
    MobileTerminalReplayEntry entry() => MobileTerminalReplayEntry(
      source: source,
      sessionId: 'session',
      cols: terminal.viewWidth,
      rows: terminal.viewHeight,
      snapshot: proof,
      terminal: terminal,
    );
    void store() => expect(cache.put('a', cache.generation, entry()), isTrue);
    ({
      MobileTerminalReplayEntry? retained,
      MobileTerminalReplayHistory? history,
    })
    prepare(List<int> bytes) => cache.prepare(
      tabId: 'a',
      source: source,
      sessionId: 'session',
      cols: terminal.viewWidth,
      rows: terminal.viewHeight,
      snapshot: bytes,
    );
    // Capture does not alias the client's writable bytes.
    raw[0] = 0x5a;
    store();
    final unchanged = prepare(original);
    expect(unchanged.retained?.terminal, same(terminal));
    expect(unchanged.history, same(proof));
    final bytes = <int>[...original];
    for (var i = 0; i < MobileTerminalReplayHistory.maxChunks * 3; i++) {
      store();
      final byte = 0x41 + i % 26;
      bytes.add(byte);
      final input = Uint8List.fromList(bytes);
      final result = prepare(input);
      expect(result.retained?.terminal, same(terminal));
      final next = result.history!;
      expect(next.length, bytes.length);
      expect(
        next.debugChunkCount,
        lessThanOrEqualTo(MobileTerminalReplayHistory.maxChunks),
      );
      if (proof.debugChunkCount < MobileTerminalReplayHistory.maxChunks) {
        expect(next.debugSharedPrefixBytes(proof), proof.length);
      } else {
        expect(next.debugChunkCount, 1);
      }
      input[input.length - 1] = 0x21;
      proof = next;
      terminal.write(String.fromCharCode(byte));
    }
    store();
    expect(prepare(bytes).history, same(proof));
    store();
    final unsafe = prepare([...bytes, ...utf8.encode('\x1b[6n')]);
    expect(unsafe.retained, isNull);
    expect(unsafe.history, isNull);
    expect(cache.length, 0);
  });

  test(
    'UI proof shares immutable transport chunks across confirmed attaches',
    () {
      final cache = MobileTerminalReplayCache();
      addTearDown(cache.dispose);
      final source = Object();
      final raw = TerminalSnapshotBytes.copyOf(utf8.encode('safe history'));
      final proof = MobileTerminalReplayCache.capture(raw)!;
      final terminal = Terminal()..write('safe history');
      addTearDown(terminal.dispose);
      final entry = MobileTerminalReplayEntry(
        source: source,
        sessionId: 'session',
        cols: terminal.viewWidth,
        rows: terminal.viewHeight,
        snapshot: proof,
        terminal: terminal,
      );
      expect(cache.put('a', cache.generation, entry), isTrue);
      final extended = raw.append(utf8.encode(' new'));
      final result = cache.prepare(
        tabId: 'a',
        source: source,
        sessionId: 'session',
        cols: terminal.viewWidth,
        rows: terminal.viewHeight,
        snapshot: extended,
      );
      expect(result.retained, same(entry));
      expect(result.history!.debugSharedPrefixBytes(proof), raw.length);
      final independentlyCaptured = MobileTerminalReplayCache.capture(
        extended,
      )!;
      expect(
        result.history!.debugSharedPrefixBytes(independentlyCaptured),
        extended.length,
      );
    },
  );

  test('large cache-hit validates suffix and shares immutable prefix', () {
    final cache = MobileTerminalReplayCache();
    addTearDown(cache.dispose);
    final source = Object();
    final text = '\x1b[H\x1b[32mWorking 中文😀\x1b[0m\x1b[K';
    final bytes = utf8.encode(text * 14000);
    final suffix = utf8.encode('\x1b[2;1Hdone');
    final snapshot = Uint8List.fromList([...bytes, ...suffix]);
    final proof = MobileTerminalReplayCache.capture(bytes)!;
    final terminal = Terminal()..write(utf8.decode(bytes));
    addTearDown(terminal.dispose);
    final entry = MobileTerminalReplayEntry(
      source: source,
      sessionId: 'session',
      cols: terminal.viewWidth,
      rows: terminal.viewHeight,
      snapshot: proof,
      terminal: terminal,
    );
    void hit() {
      expect(cache.put('a', cache.generation, entry), isTrue);
      final result = cache.prepare(
        tabId: 'a',
        source: source,
        sessionId: 'session',
        cols: terminal.viewWidth,
        rows: terminal.viewHeight,
        snapshot: snapshot,
      );
      expect(result.retained, same(entry));
      expect(result.history!.debugSharedPrefixBytes(proof), bytes.length);
      expect(result.history!.length, snapshot.length);
    }

    MobileTerminalReplayCache.capture(snapshot);
    hit();
    const repeats = 40;
    final fullClock = Stopwatch()..start();
    for (var i = 0; i < repeats; i++) {
      expect(
        MobileTerminalReplayCache.capture(snapshot)?.length,
        snapshot.length,
      );
    }
    fullClock.stop();
    final deltaClock = Stopwatch()..start();
    for (var i = 0; i < repeats; i++) {
      hit();
    }
    deltaClock.stop();
    debugPrintSynchronously(
      'REPLAY_PROOF_BENCH repeats=$repeats full_bytes=${snapshot.length} '
      'suffix_bytes=${suffix.length} shared_bytes=${bytes.length} '
      'full_scan_copy_us=${fullClock.elapsedMicroseconds} '
      'prefix_compare_suffix_us=${deltaClock.elapsedMicroseconds}',
    );
  });

  test(
    'shared workspace cache isolates equal tab IDs and retires client sources',
    () {
      final cache = MobileTerminalReplayCache();
      addTearDown(cache.dispose);
      final firstSource = Object();
      final secondSource = Object();
      const first = ('host-a', 'workspace-a', 'same-tab');
      const second = ('host-a', 'workspace-b', 'same-tab');
      const third = ('host-b', 'workspace-a', 'same-tab');
      MobileTerminalReplayEntry entry(Object source, String text) =>
          MobileTerminalReplayEntry(
            source: source,
            sessionId: 'session',
            cols: 80,
            rows: 24,
            snapshot: MobileTerminalReplayCache.capture(utf8.encode(text))!,
            terminal: Terminal()..write(text),
          );
      final a = entry(firstSource, 'workspace A');
      final b = entry(firstSource, 'workspace B');
      final c = entry(secondSource, 'other host');
      expect(cache.put(first, cache.generation, a), isTrue);
      expect(cache.put(second, cache.generation, b), isTrue);
      expect(cache.put(third, cache.generation, c), isTrue);
      String? preview(Object key, Object source) =>
          cache.previewText(tabId: key, source: source, sessionId: 'session');
      expect(preview(first, firstSource), contains('workspace A'));
      expect(preview(second, firstSource), contains('workspace B'));
      expect(preview(third, secondSource), contains('other host'));
      expect(preview(first, secondSource), isNull);

      cache.reconcileWorkspace('host-a', 'workspace-a', {
        'same-tab': 'replacement',
      });
      expect(preview(first, firstSource), isNull);
      expect(preview(second, firstSource), contains('workspace B'));
      final stale = entry(firstSource, 'stale output');
      final generation = cache.generation;
      cache.invalidateSource(firstSource, retire: true);
      expect(cache.put(first, generation, stale), isFalse);
      expect(cache.put(first, cache.generation, stale), isFalse);
      stale.terminal.dispose();
      expect(cache.length, 1);
      expect(preview(third, secondSource), contains('other host'));
    },
  );

  testWidgets(
    'workspace route reopen retains parser and memory pressure clears it off-route',
    (tester) async {
      tester.view.physicalSize = const Size(480, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final client = FakeTerminalClient();
      addTearDown(client.dispose);
      final navigatorKey = GlobalKey<NavigatorState>();
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            terminalClientProvider('host').overrideWith((ref) async => client),
            workspaceClientProvider('host').overrideWith((ref) async => client),
          ],
          child: Consumer(
            builder: (context, ref, _) {
              ref.watch(terminalClientProvider('host'));
              return MaterialApp(
                navigatorKey: navigatorKey,
                home: const Scaffold(body: Text('Workspace list')),
              );
            },
          ),
        ),
      );
      Future<void> open(String id, String text) async {
        client.tabs = [
          fakeTab(id: id, title: id, workspaceId: 'workspace-$id'),
        ];
        client.attachmentSnapshot = utf8.encode(text);
        unawaited(
          navigatorKey.currentState!.push<void>(
            MaterialPageRoute(
              builder: (_) => WorkspaceTabsScreen(
                hostId: 'host',
                workspace: WorkspaceSummary(
                  id: 'workspace-$id',
                  projectId: 'project',
                  name: id,
                  path: '/repo/$id',
                ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
      }

      Future<void> leave() async {
        navigatorKey.currentState!.pop();
        await tester.pumpAndSettle();
        expect(find.text('Workspace list'), findsOneWidget);
      }

      Terminal terminal() =>
          tester.widget<TerminalView>(find.byType(TerminalView)).terminal;

      // Calibrate the fake Host geometry before capturing replay candidates.
      await open('a', '');
      client.attachmentSnapshotCols = terminal().viewWidth;
      client.attachmentSnapshotRows = terminal().viewHeight;
      await leave();
      await open('a', 'workspace A\r\n');
      final a = terminal();
      expect(a.buffer.getText(), contains('workspace A'));
      await leave();
      await open('b', 'workspace B\r\n');
      final b = terminal();
      expect(b, isNot(same(a)));
      expect(b.buffer.getText(), contains('workspace B'));
      await leave();
      await open('a', 'workspace A\r\nnew suffix');
      expect(terminal(), same(a));
      expect(terminal().buffer.getText(), contains('new suffix'));
      await leave();
      await open('b', 'workspace B\r\n');
      expect(terminal(), same(b));
      await leave();

      // The cache's observer still runs when no terminal route is mounted.
      tester.binding.handleMemoryPressure();
      await tester.pump();
      await open('a', 'workspace A\r\nnew suffix');
      expect(terminal(), isNot(same(a)));
      expect(client.writes, isEmpty);
      await leave();
      expect(tester.takeException(), isNull);
    },
  );

  test('preview is bounded to the same session and hides concealed text', () {
    final cache = MobileTerminalReplayCache();
    addTearDown(cache.dispose);
    final source = Object();
    final history =
        "${List.generate(16, (i) => 'line-$i\r\n').join()}"
        '\x1b[8mconcealed-secret\x1b[0m\r\nlast-visible';
    final terminal = Terminal()..write(history);
    final entry = MobileTerminalReplayEntry(
      source: source,
      sessionId: 'session',
      cols: terminal.viewWidth,
      rows: terminal.viewHeight,
      snapshot: MobileTerminalReplayCache.capture(utf8.encode(history))!,
      terminal: terminal,
    );
    expect(cache.put('a', cache.generation, entry), isTrue);
    String? preview(Object? client, String? session) =>
        cache.previewText(tabId: 'a', source: client, sessionId: session);
    final text = preview(source, 'session')!;
    expect(text, contains('last-visible'));
    expect(text, isNot(contains('concealed-secret')));
    expect(text, isNot(contains('line-0')));
    expect(text.split('\n').length, lessThanOrEqualTo(12));
    expect(preview(Object(), 'session'), isNull);
    expect(preview(source, 'other'), isNull);
    expect(preview(null, 'session'), isNull);
    expect(preview(source, null), isNull);
    var invalidations = 0;
    cache.addListener(() => invalidations++);
    cache.clear();
    expect(invalidations, 1);
    expect(preview(source, 'session'), isNull);
  });

  testWidgets(
    'switching tabs reuses verified parsed history and confirmed live output',
    (tester) async {
      tester.view.physicalSize = const Size(360, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final client = FakeTerminalClient()
        ..tabs = [
          fakeTab(id: 'a', title: 'First'),
          fakeTab(id: 'b', title: 'Second'),
          for (final id in ['c', 'd', 'e', 'f'])
            fakeTab(id: id, title: id.toUpperCase()),
        ];
      addTearDown(client.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            terminalClientProvider('host').overrideWith((ref) async => client),
            workspaceClientProvider('host').overrideWith((ref) async => client),
          ],
          child: const MaterialApp(
            home: WorkspaceTabsScreen(
              hostId: 'host',
              initialTabId: 'a',
              workspace: WorkspaceSummary(
                id: 'workspace-1',
                projectId: 'project',
                name: 'Workspace',
                path: '/repo',
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      Terminal terminal() =>
          tester.widget<TerminalView>(find.byType(TerminalView)).terminal;
      client.attachmentSnapshotCols = terminal().viewWidth;
      client.attachmentSnapshotRows = terminal().viewHeight;
      final history = '\x1b[32m0123456789 中文😀\x1b[0m\r\n' * 1200;
      client.attachmentSnapshot = utf8.encode(history);

      Future<void> select(String title) => _selectChip(tester, title);

      await select('Second');
      final second = terminal();
      expect(second.buffer.getText(), contains('0123456789 中文😀'));
      await select('First');
      expect(terminal(), isNot(same(second)));
      final warmAttachments = client.attachments.length;
      await select('Second');
      expect(terminal(), same(second));
      expect(client.attachments.length, warmAttachments);
      expect(find.text('Cached preview · verifying terminal'), findsNothing);
      await select('First');
      // Only the newly appended historical suffix needs to be parsed, and
      // only after this tab has left the warm set.
      const suffix = 'additional e\u0301 中文😀\r\n';
      await _evictTab(tester, client, 'Second');
      await select('First');
      client.attachmentSnapshot = utf8.encode(history + suffix);
      final delayedAttach = Completer<void>();
      client.attachCompletion = delayedAttach.future;
      final attachmentCount = client.attachments.length;
      await _tapChip(tester, 'Second');
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 16));
      const previewKey = ValueKey('cached-terminal-preview-text');
      final preview = find.byKey(previewKey);
      expect(find.text('Cached preview · verifying terminal'), findsOneWidget);
      expect(tester.widget<Text>(preview).data, contains('0123456789 中文😀'));
      expect(find.byType(TerminalView), findsNothing);
      expect(client.attachments.length, attachmentCount + 1);
      expect(client.writes, isEmpty);
      final animation = find.ancestor(
        of: preview,
        matching: find.byWidgetPredicate(
          (widget) =>
              widget is FractionalTranslation && widget.translation.dx > 0,
        ),
      );
      expect(animation, findsOneWidget);
      await tester.pump(const Duration(milliseconds: 1000));
      expect(preview, findsOneWidget);
      expect(find.byType(TerminalView), findsNothing);
      client.attachCompletion = null;
      delayedAttach.complete();
      await tester.pumpAndSettle();
      expect(preview, findsNothing);
      expect(terminal(), same(second));
      final expected =
          Terminal(maxLines: 40000, preserveOrphanCombiningMarks: true)
            ..resize(second.viewWidth, second.viewHeight)
            ..write(history + suffix);
      expect(terminal().buffer.getText(), expected.buffer.getText());
      expect(terminal().buffer.cursorX, expected.buffer.cursorX);
      expect(terminal().buffer.cursorY, expected.buffer.cursorY);
      final actualLines = terminal().mainBuffer.lines;
      final expectedLines = expected.mainBuffer.lines;
      expect(actualLines.length, expectedLines.length);
      for (var line = 0; line < actualLines.length; line++) {
        final actual = actualLines[line];
        final reference = expectedLines[line];
        expect(actual.length, reference.length);
        for (var column = 0; column < actual.length; column++) {
          expect(actual.getForeground(column), reference.getForeground(column));
          expect(actual.getBackground(column), reference.getBackground(column));
          expect(actual.getCodePoint(column), reference.getCodePoint(column));
          expect(actual.getWidth(column), reference.getWidth(column));
        }
      }
      expected.dispose();
      expect(
        client.writes,
        isEmpty,
        reason: 'no historical or hidden PTY input',
      );

      // Safe, fully drained live bytes stay on the mounted parser. A warm
      // return does not ask the host to confirm them again.
      const live = '\x1b[34mconfirmed live\x1b[0m\r\n';
      client.emitOutput('session-b', Uint8List.fromList(utf8.encode(live)));
      await tester.pumpAndSettle();
      await tester.pump(const Duration(milliseconds: 50));
      client.attachmentSnapshot = utf8.encode(history + suffix + live);
      final liveAttachments = client.attachments.length;
      await select('F');
      await select('Second');
      expect(terminal(), same(second));
      expect(client.attachments.length, liveAttachments);
      expect(terminal().buffer.getText(), contains('confirmed live'));

      // Those bytes remain while the parser stays mounted. Once the view is
      // evicted, a snapshot that does not confirm them cannot restore them.
      client.emitOutput(
        'session-b',
        Uint8List.fromList(utf8.encode('unconfirmed')),
      );
      await tester.pumpAndSettle();
      await tester.pump(const Duration(milliseconds: 50));
      await select('F');
      await select('Second');
      expect(terminal(), same(second));
      expect(terminal().buffer.getText(), contains('unconfirmed'));
      client.attachmentSnapshot = utf8.encode(history + suffix + live);
      await _evictTab(tester, client, 'Second');
      await select('Second');
      expect(terminal(), isNot(same(second)));
      expect(terminal().buffer.getText(), isNot(contains('unconfirmed')));
      final afterLive = terminal();
      // A scalar split over live frames is now eligible once complete.
      final split = utf8.encode('中');
      client.emitOutput(
        'session-b',
        Uint8List.fromList(split.take(2).toList()),
      );
      client.emitOutput(
        'session-b',
        Uint8List.fromList(split.skip(2).toList()),
      );
      await tester.pumpAndSettle();
      await tester.pump(const Duration(milliseconds: 50));
      client.attachmentSnapshot = utf8.encode('$history$suffix$live中');
      await _evictTab(tester, client, 'Second');
      await select('Second');
      expect(terminal(), same(afterLive));
      expect(terminal().buffer.getText(), contains('confirmed live'));
      final afterSplit = terminal();
      await _evictTab(tester, client, 'Second');
      final pressureAttach = Completer<void>();
      client.attachCompletion = pressureAttach.future;
      await _tapChip(tester, 'Second');
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 16));
      expect(find.byKey(previewKey), findsOneWidget);
      tester.binding.handleMemoryPressure();
      await tester.pump();
      expect(find.byKey(previewKey), findsNothing);
      expect(find.byType(TerminalView), findsNothing);
      client.attachCompletion = null;
      pressureAttach.complete();
      await tester.pumpAndSettle();
      expect(
        terminal(),
        isNot(same(afterSplit)),
        reason:
            'memory pressure invalidates inactive and in-flight cache entries',
      );
      expect(
        client.calls.where((call) => call == 'detach session-b'),
        isNotEmpty,
      );
      expect(
        client.calls.where((call) => call.startsWith('terminate ')),
        isEmpty,
      );
      expect(tester.takeException(), isNull);
    },
  );
  testWidgets(
    'four small tabs keep emulator identity and memory pressure clears transport too',
    (tester) async {
      tester.view.physicalSize = const Size(480, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final client = _PressureAwareFakeClient()
        ..tabs = [
          for (final id in ['a', 'b', 'c', 'd'])
            fakeTab(id: id, title: id.toUpperCase()),
        ];
      addTearDown(client.dispose);
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            terminalClientProvider('host').overrideWith((ref) async => client),
            workspaceClientProvider('host').overrideWith((ref) async => client),
          ],
          child: const MaterialApp(
            home: WorkspaceTabsScreen(
              hostId: 'host',
              initialTabId: 'a',
              workspace: WorkspaceSummary(
                id: 'workspace-1',
                projectId: 'project',
                name: 'Workspace',
                path: '/repo',
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      Terminal terminal() =>
          tester.widget<TerminalView>(find.byType(TerminalView)).terminal;
      client.attachmentSnapshotCols = terminal().viewWidth;
      client.attachmentSnapshotRows = terminal().viewHeight;
      client.attachmentSnapshot = utf8.encode('small reusable TUI\r\n');
      Future<void> select(String id) async {
        await tester.tap(find.text(id.toUpperCase()).hitTestable());
        await tester.pumpAndSettle();
      }

      final originals = <String, Terminal>{};
      for (final id in ['b', 'c', 'd', 'a']) {
        await select(id);
        originals[id] = terminal();
      }
      var hits = 0;
      for (var lap = 0; lap < 3; lap++) {
        for (final id in ['b', 'c', 'd', 'a']) {
          await select(id);
          expect(terminal(), same(originals[id]), reason: 'tab $id, lap $lap');
          hits++;
        }
      }
      debugPrintSynchronously(
        'MULTITAB_REPLAY_CACHE revisits=$hits hits=$hits tabs=4',
      );
      tester.binding.handleMemoryPressure();
      await tester.pump();
      expect(client.pressureClears, 1);
      await select('b');
      expect(terminal(), isNot(same(originals['b'])));
      expect(client.writes, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('alternate-screen TUI retains verified parser and screen state', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(360, 720);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final client = FakeTerminalClient()
      ..tabs = [
        fakeTab(id: 'a', title: 'First'),
        fakeTab(id: 'b', title: 'Second'),
        for (final id in ['c', 'd', 'e', 'f'])
          fakeTab(id: id, title: id.toUpperCase()),
      ];
    addTearDown(client.dispose);
    await tester.pumpWidget(
      ProviderScope(
        overrides: [
          terminalClientProvider('host').overrideWith((ref) async => client),
          workspaceClientProvider('host').overrideWith((ref) async => client),
          terminalSnapshotDecoderProvider.overrideWithValue(
            (bytes, end) async => decodeTerminalSnapshotPrefix(bytes, end),
          ),
        ],
        child: const MaterialApp(
          home: WorkspaceTabsScreen(
            hostId: 'host',
            initialTabId: 'a',
            workspace: WorkspaceSummary(
              id: 'workspace-1',
              projectId: 'project',
              name: 'Workspace',
              path: '/repo',
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    Terminal terminal() =>
        tester.widget<TerminalView>(find.byType(TerminalView)).terminal;
    client.attachmentSnapshotCols = terminal().viewWidth;
    client.attachmentSnapshotRows = terminal().viewHeight;
    final history =
        'inactive-shell-history\r\n\x1b[?1049h\x1b[?1002;1006h'
        '\x1b[?25l\x1b[2J\x1b[H'
        "${'\x1b[H\x1b[32mWorking 中文😀\x1b[0m\x1b[K' * 1200}";
    client.attachmentSnapshot = utf8.encode(history);
    Future<void> select(String title) => _selectChip(tester, title);

    await select('Second');
    final original = terminal();
    expect(original.isUsingAltBuffer, isTrue);
    expect(original.mouseMode, MouseMode.upDownScrollDrag);
    final warmAttachments = client.attachments.length;
    await select('First');
    await select('Second');
    expect(terminal(), same(original));
    expect(client.attachments.length, warmAttachments);
    // The same CSI and UTF-8 scalar are split at arbitrary wire boundaries.
    const live = '\x1b[4;2H\x1b[31m更新😀\x1b[0m\x1b[K';
    for (final byte in utf8.encode(live)) {
      client.emitOutput('session-b', Uint8List.fromList([byte]));
    }
    await tester.pumpAndSettle();
    await tester.pump(const Duration(milliseconds: 50));
    final suffix = '\x1b[6;1H\x1b[34m完成\x1b[0m';
    final full = history + live + suffix;
    client.attachmentSnapshot = utf8.encode(full);
    await _evictTab(tester, client, 'Second');
    final attach = Completer<void>();
    client.attachCompletion = attach.future;
    await _tapChip(tester, 'Second');
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 16));
    final preview = tester
        .widget<Text>(
          find.byKey(const ValueKey('cached-terminal-preview-text')),
        )
        .data;
    expect(preview, contains('Working 中文😀'));
    expect(preview, isNot(contains('inactive-shell-history')));
    expect(find.byType(TerminalView), findsNothing);
    client.attachCompletion = null;
    attach.complete();
    await tester.pumpAndSettle();
    expect(terminal(), same(original));
    expect(terminal().isUsingAltBuffer, isTrue);
    expect(terminal().mouseMode, MouseMode.upDownScrollDrag);
    final expected =
        Terminal(maxLines: 40000, preserveOrphanCombiningMarks: true)
          ..resize(original.viewWidth, original.viewHeight)
          ..write(full);
    addTearDown(expected.dispose);
    expect(terminal().buffer.getText(), expected.buffer.getText());
    expect(terminal().mainBuffer.getText(), expected.mainBuffer.getText());
    expect(terminal().buffer.cursorX, expected.buffer.cursorX);
    expect(terminal().buffer.cursorY, expected.buffer.cursorY);
    for (var row = 0; row < expected.buffer.lines.length; row++) {
      final actual = terminal().buffer.lines[row];
      final reference = expected.buffer.lines[row];
      expect(actual.length, reference.length);
      for (var col = 0; col < actual.length; col++) {
        expect(actual.getAttributes(col), reference.getAttributes(col));
        expect(actual.getForeground(col), reference.getForeground(col));
        expect(actual.getBackground(col), reference.getBackground(col));
        expect(actual.getCodePoint(col), reference.getCodePoint(col));
      }
    }
    expect(client.writes, isEmpty);
    debugPrintSynchronously(
      'TUI_REPLAY_CACHE full_bytes=${utf8.encode(full).length} '
      'suffix_bytes=${utf8.encode(suffix).length} retained_emulator=true',
    );
    // A partial command must not transfer ownership on detach.
    client.emitOutput('session-b', Uint8List.fromList([0x1b, 0x5b, 0x33]));
    await tester.pumpAndSettle();
    await tester.pump(const Duration(milliseconds: 50));
    await _evictTab(tester, client, 'Second');
    await select('Second');
    expect(terminal(), isNot(same(original)));
    expect(terminal().buffer.getText(), expected.buffer.getText());
    // A replacing snapshot establishes a fresh, independently safe boundary.
    const replacement = '\x1b[?1049h\x1b[Hnew TUI';
    client.emitOutput(
      'session-b',
      Uint8List.fromList(utf8.encode(replacement)),
      replacesScrollback: true,
      snapshotCols: client.attachmentSnapshotCols,
      snapshotRows: client.attachmentSnapshotRows,
    );
    await tester.pumpAndSettle();
    final replacementTerminal = terminal();
    expect(replacementTerminal.isUsingAltBuffer, isTrue);
    expect(replacementTerminal.buffer.getText(), contains('new TUI'));
    // A large retained suffix exercises background decoding as well as
    // preserving the stream-internal BOM rather than treating it as initial.
    final largeSuffix = "\ufeff${'\x1b[H中文😀\x1b[K' * 5000}";
    client.attachmentSnapshot = utf8.encode(replacement + largeSuffix);
    await _evictTab(tester, client, 'Second');
    await select('Second');
    expect(terminal(), same(replacementTerminal));
    final replacementReference =
        Terminal(maxLines: 40000, preserveOrphanCombiningMarks: true)
          ..resize(
            replacementTerminal.viewWidth,
            replacementTerminal.viewHeight,
          )
          ..write(replacement + largeSuffix);
    addTearDown(replacementReference.dispose);
    expect(terminal().buffer.getText(), replacementReference.buffer.getText());
    expect(terminal().buffer.cursorX, replacementReference.buffer.cursorX);
    expect(terminal().buffer.cursorY, replacementReference.buffer.cursorY);
    expect(client.writes, isEmpty);
    expect(tester.takeException(), isNull);
  });
}

class _PressureAwareFakeClient extends FakeTerminalClient
    implements MobileTerminalCacheControl {
  int pressureClears = 0;

  @override
  void discardTerminalSnapshotCache() => pressureClears++;
}
