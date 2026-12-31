import 'package:flutter_test/flutter_test.dart';

import '../../tool/testing/changed_test_selection.dart';
import '../../tool/testing/changed_tests.dart';

const _repository = <String, String>{
  'pubspec.yaml':
      'name: alera\ndependencies:\n  shared:\n    path: packages/shared\n',
  'lib/a.dart': "import 'package:shared/shared.dart';",
  'lib/b.dart': "import 'a.dart'\n    if (dart.library.io) 'native.dart';",
  'lib/native.dart': '',
  'lib/lonely.dart': '',
  'lib/icon.dart': "const icon = 'assets/logo/icon.png';",
  'assets/logo/icon.png': '',
  'tool/release/pack.ps1': '',
  'makefile': '',
  'docs/readme.md': '',
  'test/unit/a_test.dart': "import 'package:alera/a.dart';",
  'test/unit/b_test.dart': "import 'package:alera/b.dart';",
  'test/unit/c_test.dart': "import 'support.dart';",
  'test/unit/d_test.dart': "const name = 'main.rs'; makefile();",
  'test/unit/e_test.dart': "import 'package:alera/icon.dart';",
  'test/unit/pack_test.dart': "File(p.join('tool', 'release', 'pack.ps1'));",
  'test/unit/terminal_host_frames_test.dart': '',
  'test/unit/support.dart': '',
  'test/unit/scan_test.dart': "Directory('lib/checked').listSync();",
  'lib/checked/new.dart': '',
  'test/fixtures/wire/hello.json': '',
  'test/unit/wire_test.dart': r"File('test/fixtures/wire/$name');",
  'packages/shared/pubspec.yaml': 'name: shared\n',
  'packages/shared/lib/shared.dart': "export 'src/one.dart';",
  'packages/shared/lib/src/one.dart': '',
  'packages/shared/test/one_test.dart': "import 'package:shared/shared.dart';",
  'packages/shared/test/two_test.dart': '',
  'packages/shared/test/three_test.dart': '',
  'rust/Cargo.lock': '',
  'rust/alera-cli/Cargo.toml': '',
  'rust/alera-cli/src/main.rs': 'mod agent_quota;',
  'rust/alera-cli/src/odd_thing.rs': '',
  'rust/alera-cli/src/terminal_host/protocol.rs': '',
  'rust/alera-cli/src/terminal_host/server.rs':
      '#[path = "server/room_store.rs"]\nmod chat_store;',
  'rust/alera-cli/src/terminal_host/server/room_store.rs': '',
  'rust/alera-cli/src/terminal_host/server/mobile_files.rs':
      'fn list() { list_folder(); }',
  'rust/alera-cli/tests/clear_conformance.rs': '',
  'rust/alera-cli/tests/start_conformance.rs': '',
  'rust/alera-cli/tests/start_conformance/one.rs': '',
  'rust/alera-cli/tests/helper/mod.rs': '',
  'rust/alera-core/src/folders.rs': 'pub fn list_folder() {}',
  'rust/alera-core/src/runtime/store.rs': '',
  'rust/src/api/git.rs': '',
  'lib/src/rust/api/git.dart': '',
  'desktop_gpui/src/main.rs': '',
  'desktop_gpui/src/bridge.rs': '',
  'rust/alera-cli/src/native_rpc_bridge.rs':
      'include_str!("../../../desktop_gpui/src/bridge.rs")',
};

TestPlan _select(
  List<String> changed, {
  Set<String> versionOnly = const <String>{},
  Set<String> removed = const <String>{},
}) => selectTests(
  changed: changed,
  versionOnly: versionOnly,
  files: _repository.keys.where((file) => !removed.contains(file)),
  read: (path) => _repository[path]!,
);

TestRun? _run(TestPlan plan, String name) =>
    plan.runs.where((run) => run.name == name).firstOrNull;

Iterable<String> _classic(TestPlan plan) =>
    _run(plan, 'classic app')?.files.keys ?? const <String>[];

String _host(TestPlan plan) => <String>[
  for (final run in plan.runs)
    if (run.name.startsWith('Host')) run.cargo!.join(' '),
].join('\n');

void main() {
  test('takes the tests that import the change, over packages', () {
    expect(_classic(_select(<String>['lib/a.dart'])), <String>[
      'test/unit/a_test.dart',
      'test/unit/b_test.dart',
    ]);
    // A conditional import counts like the first one.
    expect(_classic(_select(<String>['lib/native.dart'])), <String>[
      'test/unit/b_test.dart',
    ]);
    final shared = _select(<String>['packages/shared/lib/src/one.dart']);
    expect(_classic(shared), hasLength(2));
    expect(_run(shared, 'packages/shared')!.files, <String, List<String>>{
      'test/one_test.dart': <String>['packages/shared/lib/src/one.dart'],
    });
  });

  test('takes a changed test and the users of a test helper', () {
    expect(
      _classic(
        _select(<String>['test/unit/d_test.dart', 'test/unit/support.dart']),
      ),
      <String>['test/unit/c_test.dart', 'test/unit/d_test.dart'],
    );
  });

  test('a removed file still counts and is not run', () {
    expect(
      _classic(
        _select(
          <String>['lib/a.dart', 'test/unit/a_test.dart'],
          removed: <String>{'lib/a.dart', 'test/unit/a_test.dart'},
        ),
      ),
      <String>['test/unit/b_test.dart'],
    );
  });

  test('takes tests that read a file, but not a common name', () {
    expect(_classic(_select(<String>['tool/release/pack.ps1'])), <String>[
      'test/unit/pack_test.dart',
    ]);
    expect(_classic(_select(<String>['assets/logo/icon.png'])), <String>[
      'test/unit/e_test.dart',
    ]);
    expect(_classic(_select(<String>['rust/alera-cli/src/main.rs'])), isEmpty);
  });

  test('takes tests that go through a folder or its fixtures', () {
    expect(_classic(_select(<String>['lib/checked/new.dart'])), <String>[
      'test/unit/scan_test.dart',
    ]);
    expect(
      _classic(_select(<String>['test/fixtures/wire/hello.json'])),
      <String>['test/unit/wire_test.dart'],
    );
  });

  test('a manifest runs the package and the packages above it', () {
    final plan = _select(<String>['packages/shared/pubspec.yaml']);
    expect(plan.runs.map((run) => run.name), <String>[
      'classic app',
      'packages/shared',
    ]);
    expect(plan.runs.every((run) => run.files.isEmpty), isTrue);
  });

  test('says which changes have no test', () {
    final plan = _select(<String>['docs/readme.md', 'lib/lonely.dart']);
    expect(plan.runs, isEmpty);
    expect(plan.withoutTests, <String>['docs/readme.md', 'lib/lonely.dart']);
  });

  test('takes the area and the module name of a Host file', () {
    final host = _host(
      _select(<String>[
        'rust/alera-cli/src/terminal_host/server/room_store.rs',
      ]),
    );
    expect(host, contains('--bin alera -- '));
    expect(host, contains('room_'));
    expect(host, contains('chat_store'));
  });

  test('runs the whole Host for a file it cannot place', () {
    for (final file in <String>[
      'rust/alera-cli/src/odd_thing.rs',
      'rust/alera-cli/src/main.rs',
      'rust/Cargo.lock',
    ]) {
      expect(_run(_select(<String>[file]), 'Host, everything'), isNotNull);
    }
  });

  test('a new version alone runs only its readers', () {
    const files = <String>['rust/Cargo.lock', 'rust/alera-cli/Cargo.toml'];
    final plan = _select(files, versionOnly: files.toSet());
    expect(plan.runs, hasLength(1));
    expect(_host(plan), contains('host_status'));

    const head = '--- a/x\n+++ b/x\n@@ -3 +3 @@\n';
    const own = '$head-version = "1.0.0"\n+version = "1.0.1"\n';
    expect(changesOnlyOwnVersion(own), isTrue);
    expect(changesOnlyOwnVersion('$own-checksum = "a"\n'), isFalse);
    expect(changesOnlyOwnVersion(''), isFalse);
  });

  test('a test program runs alone and a helper runs all of them', () {
    final one = _host(
      _select(<String>['rust/alera-cli/tests/start_conformance/one.rs']),
    );
    expect(one, endsWith('--test start_conformance'));
    final all = _host(_select(<String>['rust/alera-cli/tests/helper/mod.rs']));
    expect(all, endsWith('--test clear_conformance --test start_conformance'));
  });

  test('a core file runs the parts of the Host that use it', () {
    final plan = _select(<String>['rust/alera-core/src/folders.rs']);
    expect(_run(plan, 'core')!.cargo, contains('folders'));
    expect(_host(plan), contains('mobile_'));
    expect(_run(plan, 'GPUI without a window'), isNotNull);
    expect(_run(plan, 'native bridge'), isNull);
  });

  test('a database schema runs the whole core and Host', () {
    final plan = _select(<String>['rust/alera-core/src/runtime/store.rs']);
    expect(_run(plan, 'core')!.cargo, isNot(contains('--')));
    expect(_run(plan, 'Host, everything'), isNotNull);
  });

  test('the wire format also runs the tests of its clients', () {
    final plan = _select(<String>[
      'rust/alera-cli/src/terminal_host/protocol.rs',
    ]);
    expect(_classic(plan), <String>[
      'test/unit/terminal_host_frames_test.dart',
    ]);
  });

  test('a GPUI source that the Host reads also runs those tests', () {
    final read = _select(<String>['desktop_gpui/src/bridge.rs']);
    expect(_host(read), contains('native_rpc_bridge'));
    final other = _select(<String>['desktop_gpui/src/main.rs']);
    expect(_host(other), isEmpty);
  });

  test('shortens the PATH only on Windows', () {
    const environment = <String, String>{
      'Path': r'C:\One;c:\one\;;C:\Two',
      'OTHER': 'a;a',
    };
    expect(withShortPath(environment, isWindows: true), <String, String>{
      'Path': r'C:\One;C:\Two',
      'OTHER': 'a;a',
    });
    expect(withShortPath(environment, isWindows: false), environment);
  });
}
