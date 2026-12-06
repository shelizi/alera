import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_replay_cache.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/xterm.dart';

import 'support/fake_terminal_client.dart';

void main() {
  test('safe history scanner accepts text and complete SGR only', () {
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
      utf8.encode('\x1b[?1049h'),
      utf8.encode('\x1b[6n'),
      utf8.encode('\x1b]52;c;YWJj\x07'),
      utf8.encode('\x1b[31'),
      utf8.encode('\x1b[${'1' * 129}m'),
      Uint8List(MobileTerminalReplayCache.maxSnapshotBytes + 1),
    ]) {
      expect(MobileTerminalReplayCache.isReplaySafe(unsafe), isFalse);
    }
  });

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
    }) => cache.take(
      tabId: 'a',
      source: from ?? source,
      sessionId: session,
      cols: cols,
      rows: 24,
      snapshot: MobileTerminalReplayCache.capture(utf8.encode(text)),
    );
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
    for (final id in ['a', 'b', 'c']) {
      expect(cache.put(id, cache.generation, entry('history')), isTrue);
    }
    expect(cache.length, 2);
    expect(take(), isNull);
  });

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

      Future<void> select(String title) async {
        await tester.tap(find.text(title).hitTestable());
        await tester.pumpAndSettle();
      }

      await select('Second');
      final second = terminal();
      expect(second.buffer.getText(), contains('0123456789 中文😀'));
      await select('First');
      final first = terminal();
      expect(first, isNot(same(second)));
      // Only the newly appended historical suffix needs to be parsed.
      const suffix = 'additional e\u0301 中文😀\r\n';
      client.attachmentSnapshot = utf8.encode(history + suffix);
      final delayedAttach = Completer<void>();
      client.attachCompletion = delayedAttach.future;
      final attachmentCount = client.attachments.length;
      await tester.tap(find.text('Second').hitTestable());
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

      // Safe, fully drained live bytes become part of the candidate only if
      // the next snapshot confirms the exact raw prefix.
      const live = '\x1b[34mconfirmed live\x1b[0m\r\n';
      client.emitOutput('session-b', Uint8List.fromList(utf8.encode(live)));
      await tester.pumpAndSettle();
      await tester.pump(const Duration(milliseconds: 50));
      client.attachmentSnapshot = utf8.encode(history + suffix + live);
      await select('First');
      expect(terminal(), same(first));
      await select('Second');
      expect(terminal(), same(second));
      expect(terminal().buffer.getText(), contains('confirmed live'));

      // The same bytes cannot be reused if the Host does not confirm them.
      client.emitOutput(
        'session-b',
        Uint8List.fromList(utf8.encode('unconfirmed')),
      );
      await tester.pumpAndSettle();
      await tester.pump(const Duration(milliseconds: 50));
      await select('First');
      await select('Second');
      expect(terminal(), isNot(same(second)));
      expect(terminal().buffer.getText(), isNot(contains('unconfirmed')));
      final afterLive = terminal();
      // A split UTF-8 scalar still renders correctly, but cannot independently
      // prove safe live replay at each event boundary.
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
      await select('First');
      await select('Second');
      expect(terminal(), isNot(same(afterLive)));
      expect(terminal().buffer.getText(), contains('confirmed live'));
      final afterSplit = terminal();
      await select('First');
      final pressureAttach = Completer<void>();
      client.attachCompletion = pressureAttach.future;
      await tester.tap(find.text('Second').hitTestable());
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
}
