import 'dart:async';
import 'dart:convert';

import 'package:alera/src/features/workbench/presentation/workspace_native_document_preview.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel('test/native_document_search');
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  late List<MethodCall> calls;
  late String? reply;
  late Completer<String?>? pendingPoll;
  late Completer<int>? pendingStart;
  late int navigationStatus;
  late int previewStatus;

  String results({int total = 2}) => jsonEncode({
    'error': null,
    'result': {
      'total': total,
      'hits': [
        {
          'location': '營收!A1',
          'before': '前文 ',
          'matched': '搜尋測試',
          'after': ' 後文',
        },
        {
          'location': 'Summary!B8',
          'before': '',
          'matched': '搜尋測試',
          'after': '',
        },
      ],
    },
  });

  setUp(() {
    calls = [];
    reply = results();
    pendingPoll = null;
    pendingStart = null;
    navigationStatus = 2;
    previewStatus = 1;
    messenger.setMockMethodCallHandler(channel, (call) async {
      calls.add(call);
      switch (call.method) {
        case 'open':
          return 41;
        case 'update':
          return previewStatus;
        case 'close':
          return null;
        case 'searchStart':
          return pendingStart == null ? 100 : await pendingStart!.future;
        case 'searchPoll':
          return pendingPoll == null ? reply : await pendingPoll!.future;
        case 'searchCancel':
        case 'navigationCancel':
          return null;
        case 'navigate':
          return 1;
        case 'navigationStatus':
          return navigationStatus;
        default:
          throw StateError(call.method);
      }
    });
  });
  tearDown(() => messenger.setMockMethodCallHandler(channel, null));

  Widget surface([String path = 'report.xlsx']) => MaterialApp(
    home: Scaffold(
      body: WorkspaceNativeDocumentPreview(
        root: r'C:\workspace',
        relativePath: path,
        channel: channel,
        platformEnabled: true,
        fallback: const Text('Fallback'),
        onOpenWithDefaultApplication: () {},
      ),
    ),
  );

  Future<void> tick(WidgetTester tester) async {
    await tester.pump(const Duration(milliseconds: 110));
    await tester.pump();
  }

  Future<void> begin(WidgetTester tester, {bool shortcut = false}) async {
    if (shortcut) {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
    } else {
      await tester.tap(find.text('Find in document (Ctrl+F)'));
    }
    await tester.pump();
    await tester.pump();
    await tester.enterText(
      find.byKey(const ValueKey('document-search-input')),
      '搜尋測試',
    );
    await tester.tap(find.text('Find'));
    await tick(tester);
  }

  Future<void> finish(WidgetTester tester) async {
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pump();
  }

  testWidgets(
    'Ctrl+F, Chinese search, highlighted snippets, navigation and case option',
    (tester) async {
      await tester.pumpWidget(surface());
      await tick(tester);
      await begin(tester, shortcut: true);
      expect(find.text('營收!A1'), findsOneWidget);
      expect(find.text('1/2 · 2 matches'), findsOneWidget);
      expect(find.text('Locate'), findsNothing);
      expect(
        find.textContaining('Office preview itself is not repositioned'),
        findsNothing,
      );
      final request = calls
          .lastWhere((call) => call.method == 'searchStart')
          .arguments;
      expect(request['path'], 'report.xlsx');
      expect(jsonDecode(request['request']), {
        'query': '搜尋測試',
        'case_sensitive': false,
      });
      expect(
        find.byWidgetPredicate((widget) {
          if (widget is! Text || widget.textSpan == null) return false;
          bool highlighted(InlineSpan span) {
            if (span is! TextSpan) return false;
            if (span.text == '搜尋測試' && span.style?.backgroundColor != null) {
              return true;
            }
            return span.children?.any(highlighted) ?? false;
          }

          return highlighted(widget.textSpan!);
        }),
        findsOneWidget,
      );
      await tester.tap(find.byTooltip('Next match'));
      await tester.pump();
      expect(find.text('Summary!B8'), findsOneWidget);
      expect(find.text('2/2 · 2 matches'), findsOneWidget);
      await tester.tap(find.byTooltip('Previous match'));
      await tester.pump();
      expect(find.text('營收!A1'), findsOneWidget);
      await tester.tap(find.byTooltip('Match case'));
      await tester.pump();
      expect(find.text('營收!A1'), findsNothing);
      await tester.tap(find.text('Find'));
      await tick(tester);
      expect(
        jsonDecode(
          calls
              .lastWhere((call) => call.method == 'searchStart')
              .arguments['request'],
        )['case_sensitive'],
        true,
      );
      expect(calls.where((call) => call.method == 'navigate'), isEmpty);
      await finish(tester);
    },
  );

  testWidgets(
    'Excel cell context follows matches across sheets without closing preview',
    (tester) async {
      final copied = <String>[];
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData') {
          copied.add((call.arguments as Map)['text'] as String);
        }
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
      );
      final response = jsonDecode(results()) as Map<String, dynamic>;
      final hits = response['result']['hits'] as List;
      hits[0]['cell_context'] = {
        'sheet': '營收',
        'first_row': 1,
        'first_column': 1,
        'selected_row': 0,
        'selected_column': 0,
        'hidden_sheet': false,
        'values': ['前文 搜尋測試 後文', '42', '', '', '', '', '', '', ''],
      };
      hits[1]['cell_context'] = {
        'sheet': 'Summary',
        'first_row': 7,
        'first_column': 1,
        'selected_row': 1,
        'selected_column': 1,
        'hidden_sheet': true,
        'values': ['', '', '', 'next row', '搜尋測試', '', '', '', ''],
      };
      reply = jsonEncode(response);
      await tester.pumpWidget(surface());
      await tick(tester);
      await begin(tester);
      final grid = find.byKey(const ValueKey('document-cell-context-grid'));
      final selected = find.byKey(
        const ValueKey('document-cell-context-current'),
      );
      final copyReference = find.byKey(
        const ValueKey('document-copy-cell-reference'),
      );
      final copySelected = find.byKey(
        const ValueKey('document-copy-selected-cell-reference'),
      );
      final selection = find.byKey(
        const ValueKey('document-cell-context-selection'),
      );
      expect(copied, isEmpty);
      expect(copyReference, findsOneWidget);
      expect(find.text('Locate'), findsNothing);
      expect(find.textContaining('Locate this match'), findsNothing);
      await tester.tap(copyReference);
      await tester.pump();
      expect(copied, [r"'營收'!$A$1"]);
      expect(grid, findsNothing);
      final closes = calls.where((call) => call.method == 'close').length;
      await tester.tap(find.text('View cells'));
      await tick(tester);
      expect(grid, findsOneWidget);
      expect(
        find.descendant(of: selected, matching: find.text('前文 搜尋測試 後文')),
        findsOneWidget,
      );
      expect(
        find.descendant(of: grid, matching: find.text('42')),
        findsOneWidget,
      );
      await tester.tap(
        find.byKey(const ValueKey('document-cell-context-cell-1')),
      );
      await tick(tester);
      expect(
        find.descendant(
          of: selection,
          matching: find.text('Selected cell: B1'),
          matchRoot: true,
        ),
        findsOneWidget,
      );
      expect(
        find.descendant(of: selected, matching: find.text('前文 搜尋測試 後文')),
        findsOneWidget,
      );
      expect(copied, hasLength(1));
      await tester.tap(copySelected);
      await tester.pump();
      expect(copied, [r"'營收'!$A$1", r"'營收'!$B$1"]);
      await tester.tap(find.byTooltip('Next match'));
      await tick(tester);
      expect(find.text('Summary!B8'), findsOneWidget);
      expect(
        find.descendant(
          of: selection,
          matching: find.text('Selected cell: B8'),
          matchRoot: true,
        ),
        findsOneWidget,
      );
      expect(copied, hasLength(2));
      await tester.tap(copyReference);
      await tester.pump();
      expect(copied, [r"'營收'!$A$1", r"'營收'!$B$1", r"'Summary'!$B$8"]);
      await tester.tap(
        find.byKey(const ValueKey('document-cell-context-cell-8')),
      );
      await tick(tester);
      expect(
        find.descendant(
          of: selection,
          matching: find.text('Selected cell: C9'),
          matchRoot: true,
        ),
        findsOneWidget,
      );
      await tester.tap(copySelected);
      await tester.pump();
      expect(copied.last, r"'Summary'!$C$9");
      expect(find.textContaining('Hidden sheet'), findsOneWidget);
      expect(
        find.descendant(of: selected, matching: find.text('搜尋測試')),
        findsOneWidget,
      );
      expect(
        find.descendant(of: grid, matching: find.text('next row')),
        findsOneWidget,
      );
      await tester.tap(find.byTooltip('Previous match'));
      await tick(tester);
      expect(
        find.descendant(
          of: selection,
          matching: find.text('Selected cell: A1'),
          matchRoot: true,
        ),
        findsOneWidget,
      );
      expect(
        find.descendant(of: selected, matching: find.text('前文 搜尋測試 後文')),
        findsOneWidget,
      );
      await tester.tap(find.text('Hide cells'));
      await tick(tester);
      expect(grid, findsNothing);
      expect(copySelected, findsNothing);
      await tester.tap(find.text('View cells'));
      await tick(tester);
      expect(
        find.descendant(
          of: selection,
          matching: find.text('Selected cell: A1'),
          matchRoot: true,
        ),
        findsOneWidget,
      );
      expect(calls.where((call) => call.method == 'close'), hasLength(closes));
      expect(calls.where((call) => call.method == 'searchStart'), hasLength(1));
      expect(calls.where((call) => call.method == 'navigate'), isEmpty);
      await finish(tester);
    },
  );

  testWidgets('invalid cell context retains ordinary search result', (
    tester,
  ) async {
    final response = jsonDecode(results()) as Map<String, dynamic>;
    response['result']['hits'][0]['cell_context'] = {
      'sheet': '營收',
      'first_row': 1,
      'first_column': 1,
      'selected_row': 2,
      'selected_column': 2,
      'hidden_sheet': false,
      'values': List.filled(9, 'wrong'),
    };
    reply = jsonEncode(response);
    await tester.pumpWidget(surface());
    await tick(tester);
    await begin(tester);
    expect(find.text('營收!A1'), findsOneWidget);
    expect(find.text('View cells'), findsNothing);
    expect(
      find.byKey(const ValueKey('document-copy-cell-reference')),
      findsNothing,
    );
    await finish(tester);
  });

  testWidgets('Word locates the latest hit only after preview is ready', (
    tester,
  ) async {
    previewStatus = 0;
    final response = jsonDecode(results()) as Map<String, dynamic>;
    final hits = response['result']['hits'] as List;
    hits[0]['location'] = 'Document · Paragraph 110';
    hits[1]['location'] = 'Document · Paragraph 160';
    reply = jsonEncode(response);
    await tester.pumpWidget(surface('report.docx'));
    await tick(tester);
    await begin(tester);
    expect(calls.where((call) => call.method == 'navigate'), isEmpty);
    await tester.tap(find.byTooltip('Next match'));
    await tester.pump();
    await tester.pump(const Duration(seconds: 9));
    expect(calls.where((call) => call.method == 'navigate'), isEmpty);
    previewStatus = 1;
    await tick(tester);
    await tick(tester);
    final navigation = calls.where((call) => call.method == 'navigate');
    expect(navigation, hasLength(1));
    expect(
      jsonDecode(navigation.single.arguments['request'])['location'],
      'Document · Paragraph 160',
    );
    await tick(tester);
    expect(find.text('Located in Word preview.'), findsOneWidget);
    await finish(tester);
  });

  testWidgets('Clearing search cancels the deferred Word location', (
    tester,
  ) async {
    previewStatus = 0;
    final response = jsonDecode(results()) as Map<String, dynamic>;
    response['result']['hits'][0]['location'] = 'Document · Paragraph 110';
    reply = jsonEncode(response);
    await tester.pumpWidget(surface('report.docx'));
    await tick(tester);
    await begin(tester);
    await tester.tap(find.byTooltip('Clear search'));
    await tester.pump();
    expect(find.text('搜尋測試'), findsNothing);
    previewStatus = 1;
    await tick(tester);
    await tick(tester);
    expect(calls.where((call) => call.method == 'navigate'), isEmpty);
    await finish(tester);
  });

  testWidgets('Word first, next, previous, retry and close use preview token', (
    tester,
  ) async {
    reply = jsonEncode({
      'error': null,
      'result': {
        'total': 2,
        'hits': [
          {
            'location': 'Document · Paragraph 110',
            'before': 'First ',
            'matched': '搜尋測試',
            'after': '',
          },
          {
            'location': 'Document · Paragraph 160',
            'before': 'Second ',
            'matched': '搜尋測試',
            'after': '',
          },
        ],
      },
    });
    await tester.pumpWidget(surface('report.docx'));
    await tick(tester);
    await begin(tester);
    await tick(tester);
    expect(find.text('Located in Word preview.'), findsOneWidget);
    Map request() {
      final call = calls.lastWhere((call) => call.method == 'navigate');
      expect(call.arguments['id'], 41);
      return jsonDecode(call.arguments['request']) as Map;
    }

    expect(request()['location'], 'Document · Paragraph 110');
    navigationStatus = 4;
    await tester.tap(find.byTooltip('Next match'));
    await tick(tester);
    expect(request()['location'], 'Document · Paragraph 160');
    expect(
      find.text('Could not uniquely verify the rendered match.'),
      findsOneWidget,
    );
    navigationStatus = 2;
    await tester.tap(find.text('Locate'));
    await tick(tester);
    expect(find.text('Located in Word preview.'), findsOneWidget);
    await tester.tap(find.byTooltip('Previous match'));
    await tick(tester);
    expect(request()['location'], 'Document · Paragraph 110');
    await tester.tap(find.byTooltip('Close search'));
    await tick(tester);
    expect(
      calls.where((call) => call.method == 'navigationCancel'),
      isNotEmpty,
    );
    expect(find.text('Find in document (Ctrl+F)'), findsOneWidget);
    await finish(tester);
  });

  testWidgets('cancel search and reject late reply without closing preview', (
    tester,
  ) async {
    pendingPoll = Completer<String?>();
    await tester.pumpWidget(surface());
    await tick(tester);
    final initialCloses = calls.where((call) => call.method == 'close').length;
    await begin(tester);
    expect(find.text('Searching document…'), findsOneWidget);
    await tester.tap(find.text('Cancel search'));
    await tester.pump();
    expect(
      calls.where((call) => call.method == 'searchCancel').last.arguments['id'],
      100,
    );
    expect(
      calls.where((call) => call.method == 'close'),
      hasLength(initialCloses),
    );
    pendingPoll!.complete(results());
    await tick(tester);
    expect(find.text('營收!A1'), findsNothing);
    expect(find.text('Document search canceled.'), findsOneWidget);
    await finish(tester);
  });

  testWidgets(
    'switching document cancels an in-flight start and rejects its token',
    (tester) async {
      pendingStart = Completer<int>();
      await tester.pumpWidget(surface());
      await tick(tester);
      await begin(tester);
      expect(find.text('Searching document…'), findsOneWidget);
      await tester.pumpWidget(surface('different.docx'));
      await tick(tester);
      pendingStart!.complete(222);
      await tick(tester);
      expect(
        calls
            .where((call) => call.method == 'searchCancel')
            .last
            .arguments['id'],
        222,
      );
      expect(find.byKey(const ValueKey('document-search-input')), findsNothing);
      expect(find.text('營收!A1'), findsNothing);
      await finish(tester);
    },
  );

  testWidgets(
    'explicit no-match and resource error, unsupported formats lack search',
    (tester) async {
      reply = jsonEncode({
        'error': null,
        'result': {'total': 0, 'hits': []},
      });
      await tester.pumpWidget(surface());
      await tick(tester);
      await begin(tester);
      expect(find.text('No matches'), findsOneWidget);
      reply = jsonEncode({'error': 'resource_limit', 'result': null});
      await tester.tap(find.text('Find'));
      await tick(tester);
      expect(
        find.textContaining('Document search reached its safety limit.'),
        findsOneWidget,
      );
      await tester.pumpWidget(surface('old.doc'));
      await tick(tester);
      expect(find.text('Find in document (Ctrl+F)'), findsNothing);
      expect(find.byKey(const ValueKey('document-search-input')), findsNothing);
      await finish(tester);
    },
  );
}
