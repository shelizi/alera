import 'dart:io';

import 'package:alera/src/features/workbench/application/dropped_files.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

void main() {
  late Directory temp;
  late String project;
  late String outside;

  setUp(() async {
    temp = await Directory.systemTemp.createTemp('alera-dropped-files-');
    project = p.join(temp.path, 'project');
    outside = p.join(temp.path, 'outside');
    await Directory(p.join(project, 'lib')).create(recursive: true);
    await Directory(outside).create();
  });
  tearDown(() => temp.delete(recursive: true));

  Future<String> write(String folder, String name) async {
    final file = File(p.join(folder, name));
    await file.writeAsString(name);
    return file.path;
  }

  Future<DroppedFilesPlan> plan(List<String> paths) =>
      planDroppedFiles(workspacePath: project, paths: paths);

  test(
    'tells project files from files elsewhere and keeps the order',
    () async {
      final inside = await write(p.join(project, 'lib'), 'main.dart');
      final other = await write(outside, 'todo.txt');

      final result = await plan(<String>[other, inside, other]);

      expect(result.files, hasLength(2));
      expect(result.files.first.path, other);
      expect(result.files.first.relativePath, isNull);
      expect(result.files.last.relativePath, 'lib/main.dart');
    },
  );

  test('a sibling folder with the same start is outside', () async {
    final sibling = Directory('$project-copy');
    await sibling.create();
    final file = await write(sibling.path, 'a.txt');

    expect((await plan(<String>[file])).files.single.relativePath, isNull);
  });

  test('reports folders, missing files and files over the limit', () async {
    final files = <String>[
      for (var i = 0; i < maxDroppedFiles + 3; i++)
        await write(outside, '$i.txt'),
    ];

    final result = await plan(<String>[
      outside,
      p.join(outside, 'gone.txt'),
      'relative.txt',
      '',
      ...files,
    ]);

    expect(result.files, hasLength(maxDroppedFiles));
    expect(result.overLimit, 3);
    expect(result.folders, 1);
    expect(result.missing, <String>['gone.txt']);
  });

  test('a link in the project that leads out of it opens its target', () async {
    final target = await write(outside, 'secret.txt');
    final link = Link(p.join(project, 'link.txt'));
    try {
      await link.create(target);
    } on FileSystemException {
      markTestSkipped('This account may not create links.');
      return;
    }

    final file = (await plan(<String>[link.path])).files.single;

    expect(file.relativePath, isNull);
    expect(p.basename(file.path), 'secret.txt');
  });
}
