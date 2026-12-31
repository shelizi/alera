import 'dart:convert';
import 'dart:io';

import 'package:path/path.dart' as p;

import 'changed_test_selection.dart';
import 'changed_tests.dart' show changesOnlyOwnVersion;
import 'ci_selection.dart';

/// Beyond this, a job would not get the list through its environment.
const _longestList = 100000;

const _usage = '''
Plan the tests of PR Checks, or look for failures that a plan would have missed.

  dart tool/testing/ci_test_plan.dart plan --event <name> [--base <rev>]
      [--mode compare|enforce] [--json <file>]
  dart tool/testing/ci_test_plan.dart missed --plan <file> --job classic|mobile
      --log <file>

compare, the default, still runs everything. It prints the choice that a pull
request with these changes would get, also for a push.
''';

Future<void> main(List<String> arguments) async {
  final options = <String, String>{
    for (var i = 1; i + 1 < arguments.length; i += 2)
      arguments[i]: arguments[i + 1],
  };
  switch (arguments.firstOrNull) {
    case 'plan':
      await _plan(options);
    case 'missed':
      _missed(options);
    default:
      stderr.writeln(_usage);
      exitCode = 64;
  }
}

Future<void> _plan(Map<String, String> options) async {
  final event = options['--event'] ?? 'unknown';
  final enforce = options['--mode'] == 'enforce';
  CiSelection selection;
  // Work also reaches main without a pull request, so compare looks at pushes
  // too. Nothing is taken away there.
  final asked = enforce ? event : 'pull_request';
  try {
    selection = await selectionSince(
      repoRoot: Directory.current.path,
      base: options['--base'] ?? 'HEAD^1',
      event: asked,
    );
  } catch (error) {
    // Whatever goes wrong here must not take tests away.
    selection = runEverything('the choice failed: $error');
  }

  final report = <String>[
    if (event != asked)
      'The event is $event. Shown is the choice for a pull request.',
    ...describeSelection(selection, enforce: enforce),
  ].join('\n');
  stdout.writeln(report);
  final summary = Platform.environment['GITHUB_STEP_SUMMARY'];
  if (summary != null) {
    File(summary).writeAsStringSync(
      '### Test selection\n```text\n$report\n```\n',
      mode: FileMode.append,
    );
  }
  if (options['--json'] case final path?) {
    File(path).writeAsStringSync(jsonEncode(selectionToJson(selection)));
  }
  final output = Platform.environment['GITHUB_OUTPUT'];
  if (output != null) {
    File(output).writeAsStringSync(
      outputsOf(selection, enforce: enforce),
      mode: FileMode.append,
    );
  }
}

/// The lines for `GITHUB_OUTPUT`. A job runs everything unless its value says
/// otherwise.
String outputsOf(CiSelection selection, {required bool enforce}) {
  final lines = StringBuffer();
  for (final MapEntry(key: name, value: job) in selection.jobs.entries) {
    var mode = enforce ? job.mode : 'all';
    var files = mode == 'selected' ? job.files.join(' ') : '';
    if (files.length > _longestList) {
      mode = 'all';
      files = '';
    }
    lines.writeln('$name=$mode');
    if (name != 'rust') lines.writeln('${name}_files=$files');
  }
  return lines.toString();
}

Iterable<String> describeSelection(
  CiSelection selection, {
  required bool enforce,
}) sync* {
  yield enforce
      ? 'Mode: enforce. Only the choice below runs.'
      : 'Mode: compare. Everything runs, the choice below is only reported.';
  if (selection.isFull) yield 'Runs everything: ${selection.fullReason}';
  for (final MapEntry(key: name, value: job) in selection.jobs.entries) {
    yield job.mode == 'selected'
        ? '$name: ${job.files.length} test files'
        : '$name: ${job.mode}';
    for (final file in job.files) {
      yield '  $file';
    }
  }
}

Map<String, Object> selectionToJson(CiSelection selection) => <String, Object>{
  'fullReason': selection.fullReason,
  'jobs': <String, Object>{
    for (final MapEntry(key: name, value: job) in selection.jobs.entries)
      name: <String, Object>{'mode': job.mode, 'files': job.files},
  },
};

/// The choice for what `HEAD` changed since [base]. For a pull request, the
/// first parent of the checked out merge commit is its base.
Future<CiSelection> selectionSince({
  required String repoRoot,
  required String base,
  required String event,
}) async {
  // Nothing narrows these events, so nothing needs to be read.
  if (event != 'pull_request') return runEverything('the event is $event');
  String git(List<String> arguments) {
    final result = Process.runSync(
      'git',
      arguments,
      workingDirectory: repoRoot,
      stdoutEncoding: utf8,
      stderrEncoding: utf8,
    );
    if (result.exitCode != 0) {
      throw ProcessException('git', arguments, '${result.stderr}'.trim());
    }
    return result.stdout as String;
  }

  final status = git(<String>[
    'diff',
    '--name-status',
    '--no-renames',
    '-z',
    base,
    'HEAD',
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
            git(<String>['diff', '-U0', base, 'HEAD', '--', file]),
          ))
        file,
  };
  // Reading the whole repository would not change such a choice.
  final wide = wideChange(changed, removed, versionOnly);
  if (wide != null) return wide;
  final files = <String>[
    for (final file in git(const <String>['ls-files', '-z']).split('\u0000'))
      if (file.isNotEmpty && File(p.join(repoRoot, file)).existsSync()) file,
  ];
  final sources = <String, String>{};
  return selectForCi(
    event: event,
    changed: changed,
    removed: removed,
    versionOnly: versionOnly,
    plan: selectTests(
      changed: changed,
      versionOnly: versionOnly,
      files: files,
      read: (path) => sources[path] ??= utf8.decode(
        File(p.join(repoRoot, path)).readAsBytesSync(),
        allowMalformed: true,
      ),
    ),
  );
}

void _missed(Map<String, String> options) {
  final plan = options['--plan'];
  final name = options['--job'];
  final log = options['--log'];
  if (plan == null || name == null || log == null) {
    stderr.writeln(_usage);
    exitCode = 64;
    return;
  }
  final jobs =
      (jsonDecode(File(plan).readAsStringSync()) as Map)['jobs'] as Map;
  final job = jobs[name] as Map;
  final missed = missedFailures(
    utf8.decode(File(log).readAsBytesSync(), allowMalformed: true),
    CiJob(job['mode'] as String, (job['files'] as List).cast<String>()),
  );
  if (missed.isEmpty) {
    stdout.writeln('Every failed test file of $name was selected.');
    return;
  }
  stdout.writeln('Failed but not selected:');
  missed.forEach(stdout.writeln);
  exitCode = 1;
}
