import 'dart:convert';
import 'dart:io';

import 'package:path/path.dart' as p;

import 'changed_test_selection.dart';
import 'changed_tests.dart' show changesOnlyOwnVersion;
import 'ci_selection.dart';

/// Offline: what PR Checks would have run for recent history.
///
///   dart tool/testing/ci_simulate.dart [--count 50] [--merges]
///
/// The imports of today's files stand in for those of each commit, so the
/// amounts are estimates. With --merges, each merge into the first parent
/// counts as one pull request.
void main(List<String> arguments) {
  final countAt = arguments.indexOf('--count');
  final count = countAt < 0 ? '50' : arguments[countAt + 1];
  String git(List<String> args) =>
      Process.runSync('git', args, stdoutEncoding: utf8).stdout as String;

  final files = <String>[
    for (final file in git(const <String>['ls-files', '-z']).split('\u0000'))
      if (file.isNotEmpty && File(file).existsSync()) file,
  ];
  final sources = <String, String>{};
  String read(String path) => sources[path] ??= utf8.decode(
    File(p.normalize(path)).readAsBytesSync(),
    allowMalformed: true,
  );
  int tests(String folder) => files
      .where((f) => f.startsWith(folder) && f.endsWith('_test.dart'))
      .where((f) => !f.startsWith('test/golden/'))
      .length;
  final totals = <String, int>{
    'classic': tests('test/'),
    'mobile': tests('mobile/test/'),
  };
  stdout.writeln('All test files: $totals');

  final commits = git(<String>[
    'log',
    if (arguments.contains('--merges')) ...<String>[
      '--first-parent',
      '--merges',
    ] else
      '--no-merges',
    '-n',
    count,
    '--format=%h %s',
  ]).trim().split('\n');
  final shares = <String, double>{'classic': 0, 'mobile': 0};
  var full = 0;
  var rustSkipped = 0;
  for (final line in commits) {
    final hash = line.split(' ').first;
    final status = git(<String>[
      'diff',
      '--name-status',
      '--no-renames',
      '-z',
      '$hash^1',
      hash,
    ]).split('\u0000');
    final changed = <String>[];
    final removed = <String>{};
    for (var i = 0; i + 1 < status.length; i += 2) {
      changed.add(status[i + 1]);
      if (status[i] == 'D') removed.add(status[i + 1]);
    }
    final versionOnly = <String>{
      for (final file in changed)
        if (const <String>{
              'Cargo.toml',
              'Cargo.lock',
              'pubspec.yaml',
            }.contains(p.posix.basename(file)) &&
            changesOnlyOwnVersion(
              git(<String>['diff', '-U0', '$hash^1', hash, '--', file]),
            ))
          file,
    };
    final selection =
        wideChange(changed, removed, versionOnly) ??
        selectForCi(
          event: 'pull_request',
          changed: changed,
          removed: removed,
          versionOnly: versionOnly,
          plan: selectTests(
            changed: changed,
            versionOnly: versionOnly,
            files: files,
            read: read,
          ),
        );
    final row = <String>[];
    for (final MapEntry(key: name, value: total) in totals.entries) {
      final job = selection.jobs[name]!;
      final amount = switch (job.mode) {
        'all' => total,
        'none' => 0,
        _ => job.files.length,
      };
      shares[name] = shares[name]! + amount / total;
      row.add('$name $amount');
    }
    row.add('rust ${selection.jobs['rust']!.mode}');
    if (selection.isFull) full++;
    if (selection.jobs['rust']!.mode == 'none') rustSkipped++;
    stdout.writeln('$line\n    ${row.join(', ')}');
    if (selection.isFull) stdout.writeln('    ${selection.fullReason}');
  }
  stdout.writeln(
    '\n${commits.length} changes: $full run everything, '
    '$rustSkipped skip the Rust tests.',
  );
  for (final MapEntry(key: name, value: share) in shares.entries) {
    final percent = (share / commits.length * 100).round();
    stdout.writeln('$name runs $percent% of its test files on average.');
  }
}
