import 'package:path/path.dart' as p;

import 'changed_test_selection.dart';
import 'dart_test_graph.dart';

/// The Dart packages that PR Checks can run in part, by the name of their job.
const ciProducts = <String, String>{
  'classic': 'classic app',
  'mobile': 'mobile',
};

/// Folders that several products are built from.
const _shared = <String>[
  'packages/',
  'third_party/',
  'rust_builder/',
  'mobile/rust_builder/',
];

/// The checks and the tools that decide what a check does.
const _checks = <String>[
  '.github/',
  'tool/ci/',
  'tool/debug/',
  'tool/quality/',
  'tool/testing/',
];

/// Files that decide how something is resolved, generated, linted or tested.
const _settings = <String>{
  '.gitmodules',
  'analysis_options.yaml',
  'build.rs',
  'build.yaml',
  'Cargo.lock',
  'Cargo.toml',
  'config.toml',
  'dart_test.yaml',
  'flutter_test_config.dart',
  'l10n.yaml',
  'makefile',
  'Makefile',
  'pubspec.lock',
  'pubspec.yaml',
  'pubspec_overrides.yaml',
  'rust-toolchain.toml',
};

/// What one job runs: `all`, `none`, or `selected` with its test files below
/// the folder of the package.
final class const CiJob(
  final String mode, [
  final List<String> files = const <String>[],
]);

/// What PR Checks would run for a change, and why it runs everything.
final class const CiSelection({
  required final Map<String, CiJob> jobs,

  /// Empty when the choice was narrowed.
  required final String fullReason,
}) {
  bool get isFull => fullReason.isNotEmpty;
}

const _everything = <String, CiJob>{
  'classic': CiJob('all'),
  'mobile': CiJob('all'),
  'rust': CiJob('all'),
};

CiSelection runEverything(String reason) =>
    CiSelection(jobs: _everything, fullReason: reason);

/// Narrows the checks only for a pull request whose whole reach is known.
CiSelection selectForCi({
  required String event,
  required Iterable<String> changed,
  required Set<String> removed,
  required Set<String> versionOnly,
  required TestPlan plan,
}) {
  // A push to main and every run started by hand stand for the whole check.
  if (event != 'pull_request') return runEverything('the event is $event');
  if (changed.isEmpty) return runEverything('no changed file is known');
  final wide = wideChange(changed, removed, versionOnly);
  if (wide != null) return wide;
  final unknown = plan.withoutTests.where((path) => !_isDocumentation(path));
  if (unknown.isNotEmpty) {
    return runEverything('nothing says which tests use ${unknown.first}');
  }
  return CiSelection(
    fullReason: '',
    jobs: <String, CiJob>{
      for (final MapEntry(key: job, value: name) in ciProducts.entries)
        job: _dartJob(plan.runs.where((run) => run.name == name).firstOrNull),
      'rust': CiJob(
        plan.runs.any(
              (run) =>
                  run.directory == 'rust' ||
                  run.directory.startsWith('scripts/'),
            )
            ? 'all'
            : 'none',
      ),
    },
  );
}

/// Runs everything for a change whose path alone says so, without a plan.
CiSelection? wideChange(
  Iterable<String> changed,
  Set<String> removed,
  Set<String> versionOnly,
) {
  for (final path in changed) {
    final reason = _reasonToRunAll(path, removed, versionOnly);
    if (reason != null) return runEverything('$path $reason');
  }
  return null;
}

CiJob _dartJob(TestRun? run) {
  if (run == null) return const CiJob('none');
  if (run.files.isEmpty) return const CiJob('all');
  return CiJob('selected', run.files.keys.toList());
}

bool _isDocumentation(String path) =>
    path.startsWith('docs/') || path.endsWith('.md');

String? _reasonToRunAll(
  String path,
  Set<String> removed,
  Set<String> versionOnly,
) {
  if (_shared.any(path.startsWith)) return 'is shared by several products';
  if (_checks.any(path.startsWith)) return 'decides what the checks do';
  if (_settings.contains(p.posix.basename(path)) &&
      !versionOnly.contains(path)) {
    return 'is a manifest, a lock file or a setting';
  }
  if (isInTestFolder(path)) {
    if (!path.endsWith('_test.dart')) return 'is used by tests';
    // Coverage is only measured by a full run.
    if (removed.contains(path)) return 'was removed';
  }
  if (path.startsWith('lib/') && path.contains('/domain/')) {
    return 'is under the coverage gate';
  }
  return null;
}

/// A failure as `flutter test` writes it, plainly or for GitHub Actions.
final _failedTest = RegExp(
  r'❌[^\n]*?([^\s:]+_test\.dart)|([^\s:]+_test\.dart)[^\n]*\[E\]',
);

/// Test files that failed in [log] and that [job] would not have run.
List<String> missedFailures(String log, CiJob job) {
  if (job.mode == 'all') return const <String>[];
  final missed = <String>{};
  for (final match in _failedTest.allMatches(log)) {
    final path = (match[1] ?? match[2])!.replaceAll(r'\', '/');
    final start = path.lastIndexOf('/test/');
    final file = start < 0 ? path : path.substring(start + 1);
    // Golden tests have a job of their own, which always runs.
    if (!file.startsWith('test/golden/') && !job.files.contains(file)) {
      missed.add(file);
    }
  }
  return missed.toList()..sort();
}
