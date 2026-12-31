import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'select_test_shard.dart';

/// Files per `flutter test` run.
const _batchSize = 25;

const _crashText = 'Shell subprocess crashed with segmentation fault';

enum BatchResult { passed, failed, crashed }

typedef BatchRunner = Future<BatchResult> Function(List<String> files);

/// Runs one CI shard with coverage, in batches.
///
/// On Linux the Dart VM of Flutter 3.47.2 crashes while it collects coverage
/// once a run has loaded enough libraries, and `flutter test` then waits
/// forever. The same files pass in a smaller run, so a batch that hits this
/// crash is split and run again. A failed test is never run again.
Future<void> main(List<String> args) async {
  final ShardArgs parsed;
  try {
    parsed = ShardArgs.parse(args);
  } on FormatException catch (error) {
    stderr.writeln(error.message);
    exitCode = 64;
    return;
  }
  final files = selectShard(
    onlyListed(collectTestFiles(parsed.roots, parsed.skips), parsed.only),
    total: parsed.total,
    index: parsed.index,
  );
  // An empty list would make flutter test silently run everything instead.
  if (files.isEmpty && parsed.only != null) {
    stdout.writeln('Shard ${parsed.index} has none of the selected files.');
    return;
  }
  if (files.isEmpty) {
    stderr.writeln('Shard ${parsed.index} selected no test files.');
    exitCode = 1;
    return;
  }
  stdout.writeln('shard ${parsed.index}: ${files.length} test files');

  final merged = File('coverage/lcov-shard-${parsed.index}.info');
  merged.parent.createSync(recursive: true);
  merged.writeAsStringSync('');
  final part = File('coverage/lcov-part-${parsed.index}.info');
  final failed = await runInBatches(files, (batch) async {
    if (part.existsSync()) {
      part.deleteSync();
    }
    final result = await _runFlutterTest(batch, part.path);
    if (result == BatchResult.passed) {
      // The report adds up repeated records of one source file.
      merged.writeAsStringSync(part.readAsStringSync(), mode: FileMode.append);
      part.deleteSync();
    }
    return result;
  });
  if (failed.isNotEmpty) {
    stderr.writeln('Failed batch(es):');
    for (final batch in failed) {
      stderr.writeln('  ${batch.join(' ')}');
    }
    exitCode = 1;
  }
}

/// Returns the batches that failed. All batches run, so one failure does not
/// hide the next.
Future<List<List<String>>> runInBatches(
  List<String> files,
  BatchRunner run, {
  int batchSize = _batchSize,
}) async {
  final pending = <List<String>>[
    for (var start = 0; start < files.length; start += batchSize)
      files.sublist(start, (start + batchSize).clamp(0, files.length)),
  ];
  final failed = <List<String>>[];
  while (pending.isNotEmpty) {
    final batch = pending.removeAt(0);
    switch (await run(batch)) {
      case BatchResult.passed:
        break;
      case BatchResult.crashed when batch.length > 1:
        final middle = batch.length ~/ 2;
        stdout.writeln(
          'The Dart VM crashed while collecting coverage. '
          'Running these ${batch.length} files again in two parts.',
        );
        pending.insertAll(0, <List<String>>[
          batch.sublist(0, middle),
          batch.sublist(middle),
        ]);
      case BatchResult.crashed:
      case BatchResult.failed:
        failed.add(batch);
    }
  }
  return failed;
}

Future<BatchResult> _runFlutterTest(
  List<String> files,
  String coveragePath,
) async {
  final process = await Process.start('flutter', <String>[
    'test',
    '--no-pub',
    '--coverage',
    '--coverage-path',
    coveragePath,
    ...files,
  ], runInShell: Platform.isWindows);
  var crashed = false;
  Timer? forceStop;
  Future<void> forward(Stream<List<int>> source, IOSink target) => source
      .transform(const Utf8Decoder(allowMalformed: true))
      .transform(const LineSplitter())
      .forEach((line) {
        target.writeln(line);
        if (!crashed && line.contains(_crashText)) {
          crashed = true;
          process.kill();
          forceStop = Timer(
            const Duration(seconds: 5),
            () => process.kill(ProcessSignal.sigkill),
          );
        }
      });
  final output = Future.wait(<Future<void>>[
    forward(process.stdout, stdout),
    forward(process.stderr, stderr),
  ]);
  final code = await process.exitCode;
  forceStop?.cancel();
  // A leftover child of a stopped run may keep the pipes open.
  if (crashed) {
    return BatchResult.crashed;
  }
  await output;
  return code == 0 ? BatchResult.passed : BatchResult.failed;
}
