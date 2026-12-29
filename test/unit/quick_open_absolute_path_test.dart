import 'dart:async';
import 'dart:io';

import 'package:alera/src/features/workbench/application/quick_open_path_check.dart';
import 'package:alera/src/features/workbench/domain/quick_open_absolute_path.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

void main() {
  test('recognizes Windows paths with quotes, slashes, shares and links', () {
    for (final (query, expected) in <(String, String)>[
      (r'C:\work\a.txt', r'C:\work\a.txt'),
      ('  c:/work/My File.txt\t', r'c:\work\My File.txt'),
      (r'"C:\a b\100% (x) & ^y.txt"', r'C:\a b\100% (x) & ^y.txt'),
      (r"'D:\文件\報告.docx'", r'D:\文件\報告.docx'),
      (r'C:\', r'C:\'),
      (r'\\server\share\a.txt', r'\\server\share\a.txt'),
      ('//server/share', r'\\server\share'),
      (r'\\?\C:\long\a.txt', r'C:\long\a.txt'),
      (r'\\?\UNC\server\share\a', r'\\server\share\a'),
      ('file:///C:/a%20b.txt', r'C:\a b.txt'),
      ('file://server/share/a.txt', r'\\server\share\a.txt'),
    ]) {
      expect(
        quickOpenAbsolutePath(query, pathContext: p.windows),
        expected,
        reason: query,
      );
    }
  });

  test('leaves ordinary Windows searches alone', () {
    for (final query in <String>[
      '',
      '"',
      'main.dart',
      'src/main.dart',
      r'\src\main.dart',
      '/src/main.dart',
      'C:',
      'C:main.dart',
      r'\\server',
      r'\\.\PhysicalDrive0',
      r'\\?\Volume{1}\a',
      r'"C:\a.txt',
      'C:\\a\nb',
      'file://',
      'https://example.com/a',
    ]) {
      expect(
        quickOpenAbsolutePath(query, pathContext: p.windows),
        isNull,
        reason: query,
      );
    }
  });

  test('recognizes POSIX paths from the root', () {
    String? parse(String query) =>
        quickOpenAbsolutePath(query, pathContext: p.posix);
    expect(parse(" '/home/me/a b.txt' "), '/home/me/a b.txt');
    expect(parse('file:///home/a%20b.txt'), '/home/a b.txt');
    expect(parse('/'), '/');
    for (final query in <String>['src/main.dart', '~/a', r'C:\a.txt', '']) {
      expect(parse(query), isNull, reason: query);
    }
  });

  test('an accept waits only for the path it was given for', () async {
    final lookups = <String, Completer<FileSystemEntityType>>{
      '/old': Completer<FileSystemEntityType>(),
      '/new': Completer<FileSystemEntityType>(),
    };
    final opened = <String>[];
    final check = QuickOpenPathCheck(
      entityType: (path) => lookups[path]!.future,
      onChanged: () {},
      onOpen: opened.add,
      delay: Duration.zero,
      pathContext: p.posix,
    );
    addTearDown(check.dispose);

    expect(check.update('/old'), isTrue);
    check.accept();
    await Future<void>.delayed(const Duration(milliseconds: 5));
    expect(check.update('/new'), isTrue);
    await Future<void>.delayed(const Duration(milliseconds: 5));
    lookups['/old']!.complete(FileSystemEntityType.file);
    await pumpEventQueue();
    expect(opened, isEmpty);
    expect(check.status, QuickOpenPathStatus.checking);

    check.accept();
    lookups['/new']!.complete(FileSystemEntityType.directory);
    await pumpEventQueue();
    check.accept();
    expect(opened, <String>['/new']);
    expect(check.update('new'), isFalse);
    expect(check.path, isNull);
  });

  test('a lookup error counts as missing', () async {
    final check = QuickOpenPathCheck(
      entityType: (_) async => throw const FileSystemException('offline'),
      onChanged: () {},
      onOpen: (_) => fail('must not open'),
      delay: Duration.zero,
      pathContext: p.posix,
    );
    addTearDown(check.dispose);
    check
      ..update('/share')
      ..accept();
    await Future<void>.delayed(const Duration(milliseconds: 5));
    expect(check.status, QuickOpenPathStatus.missing);
  });

  test('uses the paths of the running system by default', () {
    final here = p.join(p.current, 'a.txt');
    expect(quickOpenAbsolutePath(here), here);
  });

  test('ignores file links that do not name a local path', () {
    for (final style in <p.Style>[p.Style.windows, p.Style.posix]) {
      final context = p.Context(style: style);
      for (final link in <String>[
        'file:///%FF',
        'file://[broken',
        'file:///a%2Fb',
      ]) {
        expect(
          quickOpenAbsolutePath(link, pathContext: context),
          isNull,
          reason: '$style $link',
        );
      }
    }
  });
}
