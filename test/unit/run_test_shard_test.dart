import 'package:flutter_test/flutter_test.dart';

import '../../tool/ci/run_test_shard.dart';

void main() {
  final files = <String>[for (var i = 0; i < 7; i += 1) 'f$i'];

  test('runs every file once in batches', () async {
    final runs = <List<String>>[];
    final failed = await runInBatches(files, (batch) async {
      runs.add(batch);
      return BatchResult.passed;
    }, batchSize: 3);
    expect(failed, isEmpty);
    expect(runs.map((batch) => batch.length), <int>[3, 3, 1]);
    expect(runs.expand((batch) => batch), files);
  });

  test('splits only a batch that crashed', () async {
    final runs = <List<String>>[];
    final failed = await runInBatches(files, (batch) async {
      runs.add(batch);
      return batch.contains('f1') && batch.length > 1
          ? BatchResult.crashed
          : BatchResult.passed;
    }, batchSize: 4);
    expect(failed, isEmpty);
    expect(runs, <List<String>>[
      <String>['f0', 'f1', 'f2', 'f3'],
      <String>['f0', 'f1'],
      <String>['f0'],
      <String>['f1'],
      <String>['f2', 'f3'],
      <String>['f4', 'f5', 'f6'],
    ]);
  });

  test('keeps a failure and a file that crashes alone', () async {
    final runs = <List<String>>[];
    final failed = await runInBatches(files, (batch) async {
      runs.add(batch);
      if (batch.contains('f0')) return BatchResult.failed;
      return batch.contains('f4') ? BatchResult.crashed : BatchResult.passed;
    }, batchSize: 4);
    expect(failed, <List<String>>[
      <String>['f0', 'f1', 'f2', 'f3'],
      <String>['f4'],
    ]);
    expect(runs.where((batch) => batch.contains('f0')), hasLength(1));
  });
}
