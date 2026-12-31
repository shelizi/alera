import 'dart:io';

import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_management_ui/src/management_file_access.dart';
import 'package:alera_management_ui/src/management_file_links.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

Map<String, Object?> _file(
  String shown, {
  String? path,
  String project = 'Alera',
  String worktree = 'main',
}) => {
  'name': shown.split('/').last,
  'image': false,
  'path': ?path,
  'ref': 'ref-$shown',
  'shown': shown,
  'project': project,
  'worktree': worktree,
  'workspaceId': 'workspace-$worktree',
};

List<ManagementFileLink> _links(List<Map<String, Object?>> json) =>
    ManagementFileLink.listFrom(json, messageId: 'message');

void main() {
  late Directory folder;
  setUp(() => folder = Directory.systemTemp.createTempSync('alera-links-'));
  tearDown(() => folder.deleteSync(recursive: true));

  test('only whole names are links, the longest first', () {
    final links = _links([
      {
        'text': 'a.dart',
        'near': true,
        'files': [_file('a.dart')],
      },
      {
        'text': 'a.dart:12',
        'near': true,
        'line': 12,
        'files': [_file('a.dart')],
      },
      {'text': 'gone.dart', 'near': true, 'files': <Object?>[]},
    ]);
    expect(links, hasLength(2));
    String shown(String text) => [
      for (final (words, link) in ManagementFileLink.split(text, links))
        link == null ? words : '[$words]',
    ].join();
    expect(shown('a.dart, a.dart:12.'), '[a.dart], [a.dart:12].');
    expect(shown('請看a.dart的內容'), '請看[a.dart]的內容');
    for (final plain in ['ba.dart', 'lib/a.dart', 'a.darts', 'a.dart_x', '']) {
      expect(shown(plain), plain);
    }
  });

  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 10; i++) {
      await tester.runAsync(
        () => Future<void>.delayed(const Duration(milliseconds: 20)),
      );
      await tester.pump(const Duration(milliseconds: 50));
    }
  }

  final opened = <String>[];
  final tabs = <ManagementOpenFile>[];
  Future<void> show(
    WidgetTester tester,
    String source,
    List<ManagementFileLink> links, {
    bool local = true,
    bool workspace = false,
    bool Function(ManagementLinkedFile file, {int? line})? linked,
    bool asTabs = true,
    double width = 900,
    String content = '',
  }) async {
    opened.clear();
    tabs.clear();
    tester.view
      ..physicalSize = Size(width, 700)
      ..devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final platform = ManagementChatPlatform(
      openLinkedFile: linked,
      openWorkspaceFile: workspace
          ? (path, {line, stay = false}) async {
              opened.add('$line $stay');
              return true;
            }
          : null,
      showFile: asTabs ? tabs.add : null,
    );
    final access = ManagementFileAccess(
      platform: () => platform,
      local: local,
      fetch: (item, _) async {
        opened.add('${item.messageId}/${item.ref}');
        return Uint8List.fromList(content.codeUnits);
      },
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ManagementFileScope(
            access: access,
            child: Column(
              children: [
                ManagementMarkdown(source: source, files: links),
                ManagementLinkedWords(text: 'I wrote $source', links: links),
              ],
            ),
          ),
        ),
      ),
    );
    await tester.pump();
  }

  Future<void> press(WidgetTester tester, String words) async {
    await tester.tapOnText(find.textRange.ofSubstring(words).first);
    await settle(tester);
  }

  testWidgets('one file opens at its line and says where it belongs', (
    tester,
  ) async {
    final file = File(
      '${folder.path}/main.dart',
    )..writeAsStringSync([for (var i = 1; i <= 400; i++) 'line $i'].join('\n'));
    final links = _links([
      {
        'text': 'main.dart:120',
        'near': true,
        'line': 120,
        'files': [_file('lib/main.dart', path: file.path)],
      },
    ]);
    await show(tester, 'See `main.dart:120`.', links);
    await press(tester, 'main.dart:120');
    final tab = tabs.single;
    expect((tab.name, tab.place), ('main.dart', 'Alera › main'));
    await tester.pumpWidget(MaterialApp(home: tab.view));
    await tester.pump();
    expect(find.text('Alera › main'), findsOneWidget);
    final line = find.byKey(const Key('management-linked-line'));
    expect(
      find.descendant(of: line, matching: find.text('line 120')),
      findsOneWidget,
    );
    expect(tester.getTopLeft(line).dy, inInclusiveRange(100, 500));
    expect(find.text('line 1'), findsNothing);
  });

  testWidgets('an own message has links to web pages and to files', (
    tester,
  ) async {
    final file = File('${folder.path}/a.dart')..writeAsStringSync('x');
    final pages = <String>[];
    final access = ManagementFileAccess(
      platform: () => ManagementChatPlatform(showFile: tabs.add),
      local: true,
      fetch: (_, _) async => Uint8List(0),
    );
    tabs.clear();
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ManagementWebLinks(
            onOpen: (address, _) => pages.add(address),
            child: ManagementFileScope(
              access: access,
              child: ManagementLinkedWords(
                before: const [TextSpan(text: '@Scout ')],
                text: '看a.dart和https://alera.test/a.dart，謝謝',
                links: _links([
                  {
                    'text': 'a.dart',
                    'near': true,
                    'files': [_file('a.dart', path: file.path)],
                  },
                ]),
              ),
            ),
          ),
        ),
      ),
    );
    expect(
      find.text('@Scout 看a.dart和https://alera.test/a.dart，謝謝'),
      findsOneWidget,
    );
    await tester.tapOnText(find.textRange.ofSubstring('alera.test'));
    await tester.tapOnText(find.textRange.ofSubstring('謝謝'));
    expect(pages, ['https://alera.test/a.dart']);
    expect(tabs, isEmpty);
    await press(tester, 'a.dart');
    expect(tabs.single.name, 'a.dart');
    expect(pages, hasLength(1));
  });

  testWidgets('the editor of the open worktree gets the line', (tester) async {
    final file = File('${folder.path}/a.dart')..writeAsStringSync('x');
    await show(
      tester,
      'a.dart:7',
      _links([
        {
          'text': 'a.dart:7',
          'near': true,
          'line': 7,
          'files': [_file('a.dart', path: file.path)],
        },
      ]),
      workspace: true,
    );
    await press(tester, 'a.dart:7');
    expect(opened, ['7 true']);
    expect(tabs, isEmpty);
  });

  testWidgets('several files and those of other places are a choice', (
    tester,
  ) async {
    for (final name in ['a.dart', 'b.dart']) {
      File('${folder.path}/$name').writeAsStringSync(name);
    }
    final several = [
      _file('lib/x.dart', path: '${folder.path}/a.dart'),
      _file('test/x.dart', path: '${folder.path}/b.dart', worktree: 'two'),
    ];
    for (final width in [900.0, 380.0]) {
      await show(tester, 'x.dart and y.dart', [
        ..._links([
          {'text': 'x.dart', 'near': true, 'files': several, 'more': true},
          {
            'text': 'y.dart',
            'near': false,
            'files': [several.first],
          },
        ]),
      ], width: width);
      await press(tester, 'x.dart');
      expect(tabs, isEmpty);
      expect(find.text('Several files have this name'), findsOneWidget);
      expect(
        find.text('More files with this name are not listed.'),
        findsOneWidget,
      );
      expect(find.text('Alera › main'), findsOneWidget);
      await tester.tap(find.text('test/x.dart'));
      await settle(tester);
      expect(tabs.single.place, 'Alera › two');
      await press(tester, 'y.dart');
      expect(find.text('Found outside of this worktree'), findsOneWidget);
      expect(tabs, hasLength(1));
      await tester.tapAt(const Offset(5, 5));
      await settle(tester);
      expect(tabs, hasLength(1));
    }
  });

  testWidgets('a phone reads the file from the Host', (tester) async {
    await show(
      tester,
      'notes.txt:2',
      _links([
        {
          'text': 'notes.txt:2',
          'near': true,
          'line': 2,
          'files': [_file('notes.txt')],
        },
      ]),
      local: false,
      asTabs: false,
      width: 380,
      content: 'one\ntwo',
    );
    await press(tester, 'notes.txt:2');
    expect(opened, ['message/ref-notes.txt']);
    expect(find.text('two'), findsOneWidget);
    expect(find.text('Alera › main'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('an app may open a link where its worktree is shown', (
    tester,
  ) async {
    final asked = <String>[];
    for (final takes in [true, false]) {
      asked.clear();
      await show(
        tester,
        'notes.txt:2',
        _links([
          {
            'text': 'notes.txt:2',
            'near': true,
            'line': 2,
            'files': [_file('docs/notes.txt')],
          },
        ]),
        local: false,
        width: 380,
        content: 'one\ntwo',
        linked: (file, {line}) {
          asked.add('${file.workspaceId} ${file.shown} $line');
          return takes;
        },
      );
      await press(tester, 'notes.txt:2');
      expect(asked, ['workspace-main docs/notes.txt 2']);
      expect(tabs, hasLength(takes ? 0 : 1));
    }
  });

  testWidgets('without a file to open the words stay words', (tester) async {
    final links = _links([
      {
        'text': 'a.dart',
        'near': true,
        'files': [_file('a.dart')],
      },
    ]);
    // On this computer a file needs its path.
    await show(tester, 'a.dart', links);
    var taps = 0;
    for (final words in tester.widgetList<RichText>(find.byType(RichText))) {
      words.text.visitChildren((span) {
        if (span is TextSpan && span.recognizer != null) taps++;
        return true;
      });
    }
    expect(taps, 0);
  });
}
