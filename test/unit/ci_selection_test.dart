import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

import '../../tool/ci/select_test_shard.dart';
import '../../tool/testing/ci_selection.dart';
import '../../tool/testing/ci_test_plan.dart';
import '../../tool/testing/test_plan.dart';

const _plan = TestPlan(
  runs: <TestRun>[
    TestRun(
      name: 'classic app',
      directory: '.',
      reasons: <String>[],
      files: <String, List<String>>{'test/unit/a_test.dart': <String>[]},
    ),
    TestRun(name: 'mobile', directory: 'mobile', reasons: <String>[]),
  ],
  notes: <String>[],
  withoutTests: <String>['docs/a.md'],
);

CiSelection _select(
  String path, {
  String event = 'pull_request',
  Set<String> removed = const <String>{},
  Set<String> versionOnly = const <String>{},
  TestPlan plan = _plan,
}) => selectForCi(
  event: event,
  changed: <String>[path],
  removed: removed,
  versionOnly: versionOnly,
  plan: plan,
);

void main() {
  test('narrows a pull request to what its plan reaches', () {
    final selection = _select('lib/src/a.dart');
    expect(selection.isFull, isFalse);
    expect(selection.jobs['classic']!.mode, 'selected');
    expect(selection.jobs['classic']!.files, <String>['test/unit/a_test.dart']);
    expect(selection.jobs['mobile']!.mode, 'all');
    expect(selection.jobs['rust']!.mode, 'none');
  });

  test('runs everything for any other event', () {
    for (final event in <String>['push', 'workflow_dispatch', 'unknown']) {
      expect(_select('lib/src/a.dart', event: event).isFull, isTrue);
    }
  });

  test('runs everything when the reach of a change is not known', () {
    for (final path in <String>[
      'packages/alera_shared/lib/a.dart',
      'third_party/xterm',
      'pubspec.lock',
      'mobile/pubspec.lock',
      'rust/Cargo.lock',
      'analysis_options.yaml',
      '.github/workflows/pr.yml',
      'tool/ci/run_test_shard.dart',
      'tool/testing/ci_selection.dart',
      'tool/quality/coverage_report.dart',
      'test/widget/harness.dart',
      'mobile/test/support/fake.dart',
      'lib/src/features/a/domain/b.dart',
    ]) {
      expect(_select(path).isFull, isTrue, reason: path);
    }
    const removed = 'test/unit/a_test.dart';
    expect(_select(removed, removed: <String>{removed}).isFull, isTrue);
    expect(_select(removed).isFull, isFalse);
    const unplaced = TestPlan(
      runs: <TestRun>[],
      notes: <String>[],
      withoutTests: <String>['lib/lonely.dart'],
    );
    expect(_select('lib/lonely.dart', plan: unplaced).isFull, isTrue);
  });

  test('a new version alone is not a changed lock file', () {
    const lock = 'rust/Cargo.lock';
    expect(_select(lock, versionOnly: <String>{lock}).isFull, isFalse);
  });

  test('only enforce hands the choice to the jobs', () {
    final selection = _select('lib/src/a.dart');
    expect(outputsOf(selection, enforce: false), '''
classic=all
classic_files=
mobile=all
mobile_files=
rust=all
''');
    expect(outputsOf(selection, enforce: true), '''
classic=selected
classic_files=test/unit/a_test.dart
mobile=all
mobile_files=
rust=none
''');
  });

  test('finds the failed tests that the choice would have missed', () {
    const log = '''
00:01 +1 -1: /home/runner/work/alera/alera/test/unit/a_test.dart: x [E]
00:02 +1 -2: /home/runner/work/alera/alera/test/unit/b_test.dart: y [E]
00:03 +1 -3: loading /home/runner/work/alera/alera/test/unit/c_test.dart [E]
''';
    const job = CiJob('selected', <String>['test/unit/a_test.dart']);
    expect(missedFailures(log, job), <String>[
      'test/unit/b_test.dart',
      'test/unit/c_test.dart',
    ]);
    expect(missedFailures(log, const CiJob('all')), isEmpty);
    const github =
        '##[group]❌ /home/runner/work/alera/alera/mobile/test/d_test.dart: z (failed)';
    expect(missedFailures(github, job), <String>['test/d_test.dart']);
  });

  test('a shard takes only the listed files', () {
    final folder = Directory.systemTemp.createTempSync('selected');
    addTearDown(() => folder.deleteSync(recursive: true));
    final list = File(p.join(folder.path, 'list.txt'))
      ..writeAsStringSync('b c\n');
    expect(onlyListed(<String>['a', 'b', 'c'], list.path), <String>['b', 'c']);
    expect(onlyListed(<String>['a'], null), <String>['a']);
  });
}
