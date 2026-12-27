import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/management_agent/infra/mobile_management_file_export.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('a name from elsewhere becomes one plain file name', () {
    for (final (name, safe) in [
      ('report.pdf', 'report.pdf'),
      ('報告 1.md', '報告 1.md'),
      ('../../etc/passwd', 'passwd'),
      (r'C:\Users\me\notes.txt', 'notes.txt'),
      ('a:b?.txt', 'a_b_.txt'),
      ('.hidden', 'hidden'),
      ('trailing. ', 'trailing'),
      ('invoice\u202efdp.exe', 'invoicefdp.exe'),
      ('line\nbreak.txt', 'linebreak.txt'),
      ('..', 'file'),
      ('', 'file'),
      ('folder/', 'file'),
    ]) {
      expect(managementExportName(name), safe, reason: name);
    }
    final long = managementExportName('${'檔' * 300}.json');
    expect(long, endsWith('檔.json'));
    expect(utf8.encode(long).length, lessThanOrEqualTo(200));
    expect(
      utf8.encode(managementExportName('a.${'b' * 400}')).length,
      lessThanOrEqualTo(200),
    );
  });

  test('the shared copy is whole and does not stay', () async {
    final root = await Directory.systemTemp.createTemp('export-test-');
    addTearDown(() => root.delete(recursive: true));
    final bytes = Uint8List.fromList([1, 2, 3]);
    for (final fails in [false, true]) {
      String? shared;
      final done = shareManagementFile(
        '../plan.md',
        bytes,
        temporaryDirectory: () async => root,
        share: (params) async {
          shared = params.files!.single.path;
          expect(p.basename(shared!), 'plan.md');
          expect(await File(shared!).readAsBytes(), bytes);
          if (fails) throw StateError('no app');
          return null;
        },
      );
      if (fails) {
        await expectLater(done, throwsStateError);
      } else {
        await done;
      }
      expect(shared, isNotNull);
      expect(root.listSync(), isEmpty);
    }
  });
}
