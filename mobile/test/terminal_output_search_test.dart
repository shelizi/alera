import 'dart:convert';

import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_accessory_layout_controller.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_terminal_output_search.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_tab_view.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:xterm2/xterm.dart';

import 'support/fake_terminal_client.dart';
import 'support/memory_accessory_layout_repository.dart';

TerminalView _view(WidgetTester tester) =>
    tester.widget<TerminalView>(find.byType(TerminalView));
Finder get _query => find.widgetWithText(TextField, 'Find in terminal');

Future<void> _mount(WidgetTester tester, FakeTerminalClient client) async {
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(tester.view.resetViewInsets);
  addTearDown(client.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        terminalClientProvider('host-1').overrideWith((_) async => client),
        workspaceClientProvider('host-1').overrideWith((_) async => client),
        accessoryLayoutRepositoryProvider.overrideWithValue(
          MemoryAccessoryLayoutRepository(),
        ),
      ],
      child: MaterialApp(
        theme: buildAleraMobileDarkTheme(),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(1.25)),
          child: child!,
        ),
        home: const Scaffold(
          body: TerminalTabView(
            hostId: 'host-1',
            workspaceId: 'workspace-1',
            tabId: 'tab-1',
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await tester.ensureVisible(finder);
  await tester.pumpAndSettle();
  expect(finder.hitTestable(), findsOneWidget);
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

void _emit(FakeTerminalClient client, String text, {bool replace = false}) =>
    client.emitOutput(
      'session-tab-1',
      .fromList(utf8.encode(text)),
      replacesScrollback: replace,
    );

List<String> _clipboard(WidgetTester tester) {
  final copied = <String>[];
  final messenger = tester.binding.defaultBinaryMessenger;
  messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
    if (call.method == 'Clipboard.setData') {
      copied.add(call.arguments['text'] as String);
    }
    return null;
  });
  addTearDown(
    () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
  );
  return copied;
}

void main() {
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));

  test('literal Unicode search resolves soft-wrapped cell ranges and hides concealed rows', () {
    final terminal = Terminal(maxLines: 100);
    addTearDown(terminal.dispose);
    terminal.resize(10, 5);
    terminal.write(
      '01234567中文😀ABC\r\n[hello]\r\n\x1b[8mhidden\x1b[0m\r\nVISIBLE',
    );
    final wrapped = searchMobileTerminalOutput(terminal, '中文😀abc').hits.single;
    expect(wrapped.text, '中文😀ABC');
    final range = wrapped.resolve(terminal)!;
    expect(range.begin.y, lessThan(range.end.y));
    expect(terminal.buffer.getText(range), '中文😀ABC');
    expect(
      searchMobileTerminalOutput(terminal, '中文😀abc', caseSensitive: true).hits,
      isEmpty,
    );
    expect(searchMobileTerminalOutput(terminal, '[').hits.single.text, '[');
    expect(searchMobileTerminalOutput(terminal, 'hidden').hits, isEmpty);
    expect(searchMobileTerminalOutput(terminal, 'VISIBLE').hits, hasLength(1));
  });

  test('row observation survives scrolling but rejects overwritten, hidden, resized, and alternate buffers', () {
    final terminal = Terminal(maxLines: 80);
    addTearDown(terminal.dispose);
    terminal.resize(24, 4);
    terminal.write('old target\r\n');
    final original = searchMobileTerminalOutput(terminal, 'target').hits.single;
    for (var i = 0; i < 15; i++) {
      terminal.write('line $i\r\n');
    }
    expect(original.resolve(terminal), isNotNull);
    terminal.write('\x1b[?1049h');
    expect(original.resolve(terminal), isNull);
    terminal.write('alt target');
    expect(
      searchMobileTerminalOutput(terminal, 'target').alternateScreen,
      isTrue,
    );
    terminal.write('\x1b[?1049l');
    expect(original.resolve(terminal), isNotNull);
    terminal.resize(30, 4);
    expect(original.resolve(terminal), isNull);
    for (var i = 0; i < 100; i++) {
      terminal.write('evict $i\r\n');
    }
    expect(searchMobileTerminalOutput(terminal, 'target').hits, isEmpty);

    final live = Terminal();
    addTearDown(live.dispose);
    live.write('same target');
    final hit = searchMobileTerminalOutput(live, 'target').hits.single;
    live.write('\r\x1b[2Kother target');
    expect(hit.resolve(live), isNull);
    final newer = searchMobileTerminalOutput(live, 'target').hits.single;
    live.write('\r\x1b[2K\x1b[8mother target\x1b[0m');
    expect(newer.resolve(live), isNull);
    expect(
      copyableMobileTerminalSelection(
        live,
        BufferRangeLine(CellOffset(0, 0), CellOffset(12, 0)),
      ),
      isNull,
    );
  });

  test('output search limits repeated matches without allocating unbounded results', () {
    final terminal = Terminal(maxLines: 1200);
    addTearDown(terminal.dispose);
    for (var i = 0; i < 800; i++) {
      terminal.write('match\r\n');
    }
    final result = searchMobileTerminalOutput(terminal, 'match');
    expect(result.hits, hasLength(mobileTerminalSearchLimit));
    expect(result.limited, isTrue);
    expect(
      () => searchMobileTerminalOutput(terminal, 'x' * 257),
      throwsArgumentError,
    );
  });

  testWidgets(
    'narrow phone output search navigates matches, copies, highlights and jumps to latest without PTY writes',
    (tester) async {
      final client = FakeTerminalClient()
        ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal')];
      await _mount(tester, client);
      final clipboard = _clipboard(tester);
      final text = StringBuffer('FIRST Needle\r\n');
      for (var i = 0; i < 70; i++) {
        text.write('output line $i\r\n');
      }
      text.write('LAST needle\r\n');
      _emit(client, text.toString());
      await tester.pumpAndSettle();
      final terminal = _view(tester).terminal;
      await tester.enterText(
        find.widgetWithText(TextField, 'Type a command'),
        'unsent draft',
      );
      await _tap(tester, find.byTooltip('Search Terminal'));
      tester.view.viewInsets = const FakeViewPadding(bottom: 240);
      await tester.pumpAndSettle();
      await tester.enterText(_query, 'needle');
      await _tap(tester, find.widgetWithText(FilledButton, 'Search'));
      tester.view.resetViewInsets();
      await tester.pumpAndSettle();
      expect(find.text('Match 2 / 2'), findsOneWidget);
      expect(find.text('LAST needle'), findsOneWidget);
      await _tap(tester, find.byTooltip('Previous output match'));
      expect(find.text('Match 1 / 2'), findsOneWidget);
      expect(find.text('FIRST Needle'), findsOneWidget);
      await _tap(tester, find.byTooltip('Copy output match'));
      expect(clipboard, ['Needle']);
      await _tap(tester, find.text('Match 1 / 2'));
      expect(find.textContaining('Captured line'), findsAtLeastNWidgets(2));
      await _tap(tester, find.widgetWithText(ListTile, 'Needle'));
      expect(find.text('Match 1 / 2'), findsOneWidget);
      await tester.pump(const Duration(seconds: 5));
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Show in terminal'));
      final view = _view(tester);
      expect(view.terminal, same(terminal));
      expect(view.controller!.searchHighlights, hasLength(1));
      expect(
        view.scrollController!.position.pixels,
        lessThan(view.scrollController!.position.maxScrollExtent),
      );
      expect(
        tester
            .widget<TextField>(find.widgetWithText(TextField, 'Type a command'))
            .controller!
            .text,
        'unsent draft',
      );
      expect(client.writes, isEmpty);
      await _tap(tester, find.byTooltip('Copy located match'));
      expect(clipboard, ['Needle', 'Needle']);
      await _tap(tester, find.byTooltip('Latest output'));
      expect(view.controller!.searchHighlights, isEmpty);
      expect(
        view.scrollController!.position.pixels,
        closeTo(view.scrollController!.position.maxScrollExtent, .01),
      );
      expect(client.writes, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'new snapshot rejects captured output and native selection copy is explicit',
    (tester) async {
      final client = FakeTerminalClient()
        ..tabs = [fakeTab(id: 'tab-1', title: 'Terminal')];
      await _mount(tester, client);
      final clipboard = _clipboard(tester);
      _emit(client, 'stale needle');
      await tester.pumpAndSettle();
      await _tap(tester, find.byTooltip('Search Terminal'));
      await tester.enterText(_query, 'needle');
      await _tap(tester, find.widgetWithText(FilledButton, 'Search'));
      expect(find.text('Match 1 / 1'), findsOneWidget);
      _emit(client, 'new needle', replace: true);
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Show in terminal'));
      expect(
        find.text('Output changed or was evicted. Search again.'),
        findsOneWidget,
      );
      final view = _view(tester);
      expect(view.controller!.searchHighlights, isEmpty);
      final hit = searchMobileTerminalOutput(
        view.terminal,
        'needle',
      ).hits.single;
      final range = hit.resolve(view.terminal)!;
      view.controller!.setSelection(
        view.terminal.buffer.createAnchorFromOffset(range.begin),
        view.terminal.buffer.createAnchorFromOffset(range.end),
      );
      await tester.pumpAndSettle();
      expect(
        find.byTooltip('Copy terminal selection').hitTestable(),
        findsOneWidget,
      );
      await _tap(tester, find.byTooltip('Copy terminal selection'));
      expect(clipboard, ['needle']);
      await _tap(tester, find.byTooltip('Clear terminal selection'));
      expect(view.controller!.selection, isNull);
      expect(client.writes, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );
}
