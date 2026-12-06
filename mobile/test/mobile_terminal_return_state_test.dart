import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/application/workspace_tab_visit_cache.dart';
import 'package:alera_mobile/src/features/terminal/presentation/mobile_terminal_replay_cache.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/xterm.dart';

import 'support/fake_terminal_client.dart';

void main() {
  test('draft retention is bounded, session scoped, and source scoped', () {
    final cache = WorkspaceTabVisitCache();
    final source = Object();
    const scope = ('host', 'workspace-1');
    final tabs = [
      for (var i = 0; i < 32; i++) fakeTab(id: 'tab-$i', title: 'Tab $i'),
    ];
    cache.recordTabs(scope, source, tabs);
    const value = TextEditingValue(
      text: 'unsent text',
      selection: TextSelection(baseOffset: 2, extentOffset: 6),
      composing: TextRange(start: 0, end: 3),
    );
    cache.rememberDraft(scope, tabs.first, source, value);
    expect(
      cache.draftFor(scope, tabs.first, source),
      value.copyWith(composing: TextRange.empty),
    );
    expect(cache.draftFor(scope, tabs.first, Object()), isNull);
    expect(cache.draftFor(('other', scope.$2), tabs.first, source), isNull);
    for (final tab in tabs) {
      cache.rememberDraft(scope, tab, source, value);
    }
    expect(cache.draftCount, WorkspaceTabVisitCache.maxDraftEntries);
    expect(cache.draftFor(scope, tabs.first, source), isNull);
    final large = TextEditingValue(
      text: 'x' * WorkspaceTabVisitCache.maxDraftCodeUnits,
    );
    for (final tab in tabs.take(8)) {
      cache.rememberDraft(scope, tab, source, large);
    }
    expect(
      cache.draftCodeUnits,
      lessThanOrEqualTo(WorkspaceTabVisitCache.maxTotalDraftCodeUnits),
    );
    expect(cache.draftFor(scope, tabs[7], source), large);
    cache.rememberDraft(
      scope,
      tabs[7],
      source,
      TextEditingValue(text: '${large.text}x'),
    );
    expect(cache.draftFor(scope, tabs[7], source), isNull);
    cache.rememberDraft(scope, tabs.first, source, value);
    final replacement = WorkspaceTabSummary(
      id: tabs.first.id,
      workspaceId: scope.$2,
      kind: 'terminal',
      title: 'Replacement',
      payload: {'terminalSessionId': 'replacement-session'},
    );
    cache.recordTabs(scope, source, [replacement, ...tabs.skip(1)]);
    expect(cache.draftFor(scope, tabs.first, source), isNull);
    cache.rememberDraft(scope, replacement, source, value);
    cache.forgetTab(scope, replacement.id);
    expect(cache.draftFor(scope, replacement, source), isNull);
    cache.recordTabs(scope, Object(), tabs);
    expect(cache.draftCount, 0);
    expect(cache.draftCodeUnits, 0);
  });

  test(
    'scroll anchor follows the original line and rejects another buffer',
    () {
      final terminal = Terminal(maxLines: 60)..resize(40, 10);
      addTearDown(terminal.dispose);
      terminal.write(List.generate(55, (i) => 'line $i\r\n').join());
      double extent() =>
          (terminal.mainBuffer.lines.length * 10 - 100).toDouble();
      final line = terminal.mainBuffer.lines[25];
      final anchor = MobileTerminalScrollAnchor.capture(
        terminal,
        253,
        extent(),
        100,
      )!;
      terminal.write('extra\r\n' * 12);
      expect(line.attached, isTrue);
      expect(
        anchor.resolve(terminal, extent(), 100),
        closeTo(line.index * 10 + 3, 0.01),
      );
      expect(
        MobileTerminalScrollAnchor.capture(terminal, extent(), extent(), 100),
        isNull,
      );
      terminal.write('\x1b[?1049h');
      expect(anchor.resolve(terminal, extent(), 100), isNull);
      terminal.write('\x1b[?1049l');
      terminal.write('evict\r\n' * 70);
      expect(anchor.resolve(terminal, extent(), 100), isNull);
    },
  );

  testWidgets(
    'workspace reopen restores verified parser, reading position and unsent draft',
    (tester) async {
      tester.view.physicalSize = const Size(480, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final client = FakeTerminalClient();
      addTearDown(client.dispose);
      final nav = GlobalKey<NavigatorState>();
      final container = ProviderContainer(
        overrides: [
          terminalClientProvider('host').overrideWith((ref) async => client),
          workspaceClientProvider('host').overrideWith((ref) async => client),
        ],
      );
      addTearDown(container.dispose);
      final connection = container.listen(
        terminalClientProvider('host'),
        (_, _) {},
      );
      addTearDown(connection.close);
      await tester.pumpWidget(
        UncontrolledProviderScope(
          container: container,
          child: MaterialApp(
            navigatorKey: nav,
            home: const Scaffold(body: Text('Workspace list')),
          ),
        ),
      );
      await tester.pumpAndSettle();

      final a = fakeTab(id: 'a', title: 'A', workspaceId: 'workspace-a');
      final b = fakeTab(id: 'b', title: 'B', workspaceId: 'workspace-b');
      Future<void> open(WorkspaceTabSummary tab, String text) async {
        client.tabs = [tab];
        client.attachmentSnapshot = utf8.encode(text);
        unawaited(
          nav.currentState!.push<void>(
            MaterialPageRoute(
              builder: (_) => WorkspaceTabsScreen(
                hostId: 'host',
                workspace: WorkspaceSummary(
                  id: tab.workspaceId,
                  projectId: 'project',
                  name: tab.workspaceId,
                  path: '/repo',
                ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
      }

      Future<void> leave() async {
        nav.currentState!.pop();
        await tester.pumpAndSettle();
        await tester.pump();
      }

      TerminalView view() =>
          tester.widget<TerminalView>(find.byType(TerminalView));
      final field = find.byWidgetPredicate(
        (widget) =>
            widget is TextField &&
            widget.decoration?.hintText == 'Type a command',
      );
      TextEditingController composer() =>
          tester.widget<TextField>(field).controller!;
      await open(a, '');
      client.attachmentSnapshotCols = view().terminal.viewWidth;
      client.attachmentSnapshotRows = view().terminal.viewHeight;
      await leave();

      final history = List.generate(160, (i) => 'history line $i\r\n').join();
      await open(a, history);
      final original = view().terminal;
      await tester.enterText(field, 'unsent draft 中文');
      composer().selection = const TextSelection(
        baseOffset: 2,
        extentOffset: 6,
      );
      FocusManager.instance.primaryFocus?.unfocus();
      await tester.pumpAndSettle();
      final scroll = view().scrollController!.position;
      expect(scroll.maxScrollExtent, greaterThan(100));
      scroll.jumpTo(scroll.maxScrollExtent * 0.25);
      await tester.pumpAndSettle();
      final offset = scroll.pixels;
      expect(offset, lessThan(scroll.maxScrollExtent - 100));
      await leave();
      await open(b, 'workspace B\r\n');
      expect(composer().text, isEmpty);
      await leave();

      await open(a, '${history}added output\r\n');
      expect(view().terminal, same(original));
      expect(view().scrollController!.position.pixels, closeTo(offset, 1));
      expect(composer().text, 'unsent draft 中文');
      expect(
        composer().selection,
        const TextSelection(baseOffset: 2, extentOffset: 6),
      );
      expect(client.writes, isEmpty);

      // A genuine replacement with the same tab ID must not restore its old
      // draft or scroll position.
      await leave();
      final replaced = WorkspaceTabSummary(
        id: a.id,
        workspaceId: a.workspaceId,
        kind: 'terminal',
        title: 'A',
        payload: {'terminalSessionId': 'replacement-session'},
      );
      await open(replaced, history);
      expect(view().terminal, isNot(same(original)));
      expect(composer().text, isEmpty);
      expect(
        view().scrollController!.position.pixels,
        closeTo(view().scrollController!.position.maxScrollExtent, 1),
      );
      await tester.enterText(field, 'new unsent draft');
      await tester.tap(find.byTooltip('Send'));
      await tester.pumpAndSettle();
      expect(composer().text, isEmpty);
      await leave();
      await open(replaced, history);
      expect(composer().text, isEmpty);
      expect(client.writes, hasLength(1));
      await leave();
      expect(tester.takeException(), isNull);
    },
  );
}
