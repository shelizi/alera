import 'package:path/path.dart' as p;

import 'dart_test_graph.dart';
import 'rust_test_areas.dart';
import 'test_plan.dart';

export 'test_plan.dart';

/// Files that decide how a whole package is resolved, generated or tested.
const _packageWide = <String>{
  'pubspec.yaml',
  'pubspec.lock',
  'pubspec_overrides.yaml',
  'dart_test.yaml',
  'build.yaml',
  'l10n.yaml',
  'flutter_test_config.dart',
};
const _cargoWide = <String>{
  'Cargo.toml',
  'Cargo.lock',
  'rust-toolchain.toml',
  'config.toml',
  'build.rs',
};

/// Few tests, over a client whose parts all depend on each other.
const _alwaysWhole = <String>{'web_app'};

/// Every test that opens a database goes through these.
final _databaseSchema = RegExp(r'(^store|schema\w*|\w*migrations?)$');
final _opensPort = RegExp(r'(Listener|Socket)::bind\(');

/// Tests of the Host about its own version.
const _versionReaders = <String>{'host_status', 'control_file', 'build_info'};

/// A file of the Host that other versions and other programs read.
final _contract = RegExp(
  r'^rust/alera-cli/.*/(protocol|control_file|host_capabilities|host_status|frame_codec|wire_\w+)\.rs$',
);
final _contractClient = RegExp(
  r'^(test/unit/terminal_host\w*|mobile/test/mobile_runtime\w*)_test\.dart$',
);

/// Selects the tests for [changed]. It takes more tests rather than fewer: a
/// file it cannot place runs everything of its package.
///
/// In the files of [versionOnly] only the version of an own package changed.
TestPlan selectTests({
  required Iterable<String> changed,
  Set<String> versionOnly = const <String>{},
  required Iterable<String> files,
  required ReadSource read,
}) {
  final tracked = files.toSet();
  final graph = DartTestGraph(tracked, read);
  final builder = _PlanBuilder(tracked, versionOnly, graph, read);
  for (final path in changed.toSet().toList()..sort()) {
    builder.add(path);
  }
  return builder.build();
}

final class _PlanBuilder(
  final Set<String> tracked,
  final Set<String> versionOnly,
  final DartTestGraph graph,
  final ReadSource read,
) {
  /// Test files of Dart, each with the changed files that need it.
  final _dart = <String, Set<String>>{};
  final _wholePackages = <String, Set<String>>{};
  final _cli = RustSelection();
  final _cliReasons = <String>{};
  final _coreFilters = <String>{};
  final _coreReasons = <String>{};
  var _wholeCore = false;
  var _coreLanguageNavigation = false;
  final _nativeReasons = <String>{};
  final _gpuiReasons = <String>{};
  final _hookReasons = <String>{};
  final _notes = <String>{};
  final _withoutTests = <String>[];

  late final _packages = <String>[
    for (final file in tracked)
      if (p.posix.basename(file) == 'pubspec.yaml' &&
          !file.startsWith('third_party/') &&
          tracked.any((test) => _isTestOf(p.posix.dirname(file), test)))
        p.posix.dirname(file),
  ];

  Map<String, String> _rustSources(String root) => <String, String>{
    for (final file in tracked)
      if (file.startsWith(root) && file.endsWith('.rs')) file: read(file),
  };

  late final _cliSources = _rustSources(cliRoot);
  late final _cliNames = namesOf(_cliSources);
  late final _nativeNames = namesOf(_rustSources('rust/src/'));
  late final _names = () {
    final amounts = <String, int>{};
    for (final file in tracked) {
      amounts.update(
        p.posix.basename(file),
        (amount) => amount + 1,
        ifAbsent: () => 1,
      );
    }
    return amounts;
  }();

  FileMention _mention(String path) => FileMention(
    // Tests put the names of fixtures together, but name their folder.
    path.contains('/fixtures/') ? p.posix.dirname(path) : path,
    // A file of the top folder has no folder to name.
    isCommon:
        path.contains('/') &&
        (path.contains('/fixtures/') ||
            (_names[p.posix.basename(path)] ?? 0) > 1),
  );

  void add(String path) {
    var found = false;
    final name = p.posix.basename(path);
    if (_packageWide.contains(name) && !versionOnly.contains(path)) {
      final package = p.posix.dirname(path);
      _addPackage(package, path);
      found = true;
    }
    if (path.startsWith('third_party/')) {
      final dependency = path.split('/').take(2).join('/');
      for (final package in _packages) {
        if (read(_inPackage(package, 'pubspec.yaml')).contains(dependency)) {
          _addPackage(package, path);
          found = true;
        }
      }
    }
    found |= _addDart(path);
    found |= _addRust(path);
    if (path.startsWith('integration_test/')) {
      _notes.add('Desktop E2E, run alone: flutter test $path');
      found = true;
    }
    if (!found) _withoutTests.add(path);
  }

  /// Adds [package] and every package that depends on it.
  void _addPackage(String package, String reason) {
    if (!_wholePackages.putIfAbsent(package, () => <String>{}).add(reason)) {
      return;
    }
    if (package == '.') return;
    for (final other in _packages) {
      if (other == package) continue;
      final dependency = p.posix.relative(package, from: other);
      if (RegExp(
        'path:\\s*["\']?${RegExp.escape(dependency)}["\']?\\s*(\$|#)',
        multiLine: true,
      ).hasMatch(read(_inPackage(other, 'pubspec.yaml')))) {
        _addPackage(other, reason);
      }
    }
  }

  bool _addDart(String path) {
    final seeds = <String>{};
    if (path.endsWith('.dart')) seeds.add(path);
    // The Rust bridge has one Dart file for each file.
    if (path.startsWith('rust/src/api/') && path.endsWith('.rs')) {
      final bridge = path.substring('rust/src/'.length);
      seeds.add('lib/src/rust/${p.posix.setExtension(bridge, '.dart')}');
    }
    // Code is also read as text by some tests, and an asset or a script is
    // used by its name from anywhere.
    final isCode = path.startsWith('lib/') || path.endsWith('.rs');
    seeds.addAll(graph.mentioning(_mention(path), testsOnly: isCode));
    seeds.addAll(graph.testsReadingFolderOf(path, _packages));
    if (_contract.hasMatch(path)) {
      seeds.addAll(graph.files.where(_contractClient.hasMatch));
    }
    var found = false;
    for (final file in graph.affectedBy(seeds)) {
      if (!file.endsWith('_test.dart')) continue;
      if (file.startsWith('integration_test/')) {
        _notes.add('Desktop E2E, not run here: flutter test $file');
        continue;
      }
      if (_packageOf(file) == null) continue;
      (_dart[file] ??= <String>{}).add(path);
      found = true;
    }
    return found;
  }

  bool _addRust(String path) {
    // One Host test goes through all Rust code for ports outside the tests.
    if (path.endsWith('.rs') &&
        tracked.contains(path) &&
        !path.startsWith('third_party/') &&
        read(path).contains(_opensPort)) {
      _addHost(path, () => _cli.filters.add('server_mobile_gateway_tests'));
    }
    if (path.startsWith('desktop_gpui/') ||
        path.startsWith('native_preview/')) {
      if (path.endsWith('.md')) return false;
      _gpuiReasons.add(path);
      _addHostReadersOf(path);
      _notes.add(
        'GPUI screens are not run here: cargo test --manifest-path '
        'desktop_gpui/Cargo.toml --features terminal-visual-smoke <screen> '
        '-- --ignored --test-threads=1',
      );
      return true;
    }
    if (path.startsWith('scripts/agent-hook-cas-contract-tests/')) {
      _hookReasons.add(path);
      return true;
    }
    if (path.startsWith('cloud/')) {
      _notes.add(
        'The cloud backend is not run here: '
        'cargo test --manifest-path cloud/Cargo.toml',
      );
      return true;
    }
    if (!path.endsWith('.rs') && !path.startsWith('rust/')) {
      return _addMentioningRust(path);
    }
    if (!path.startsWith('rust/') || path.endsWith('.md')) return false;

    final name = p.posix.basename(path);
    final isHostBuild = path.startsWith(cliRoot);
    if (versionOnly.contains(path)) {
      _addHost(path, () => _cli.filters.addAll(_versionReaders));
      return true;
    }
    if (_cargoWide.contains(name)) {
      _addHost(path, () => _cli.everything = true);
      if (isHostBuild) return true;
      _wholeCore = true;
      _coreReasons.add(path);
      _nativeReasons.add(path);
      _gpuiReasons.add(path);
      return true;
    }
    if (isHostBuild) {
      _addHost(
        path,
        () => selectForCliFile(_cli, path, _cliSources, changed: true),
      );
      if (path.endsWith('agent_hook_cas_contract.rs')) _hookReasons.add(path);
      return true;
    }
    if (path.startsWith(coreRoot)) {
      _addCore(path);
      return true;
    }
    _nativeReasons.add(path);
    return true;
  }

  void _addHost(String reason, void Function() select) {
    _cliReasons.add(reason);
    select();
  }

  void _addCore(String path) {
    _coreReasons.add(path);
    // GPUI is built on this crate.
    _gpuiReasons.add(path);
    final parts = path.substring(coreRoot.length).split('/');
    if (parts.first != 'src' || parts.length < 2 || !path.endsWith('.rs')) {
      _wholeCore = true;
      _cli.everything = true;
      _cliReasons.add(path);
      return;
    }
    final name = p.posix.basenameWithoutExtension(path);
    final area = p.posix.basenameWithoutExtension(parts[1]);
    if (area == 'lib') {
      _wholeCore = true;
    } else {
      _coreFilters.add('$area::');
      _coreFilters.add(name);
      _coreLanguageNavigation |= area == 'language_navigation';
    }
    if (!tracked.contains(path)) {
      // Its names are gone, so nothing tells who used them.
      _addHost(path, () => _cli.everything = true);
      _nativeReasons.add(path);
      return;
    }
    final source = read(path);
    if (_databaseSchema.hasMatch(name)) {
      _wholeCore = true;
      _addHost(path, () => _cli.everything = true);
      return;
    }
    for (final user in usersOfPublicNames(source, _cliNames)) {
      _addHost(
        path,
        () => selectForCliFile(_cli, user, _cliSources, changed: false),
      );
    }
    if (usersOfPublicNames(source, _nativeNames).isNotEmpty) {
      _nativeReasons.add(path);
    }
  }

  /// A Host test reads some GPUI sources, to compare its lists with them.
  void _addHostReadersOf(String path) {
    for (final MapEntry(key: file, value: source) in _cliSources.entries) {
      if (!source.contains(path)) continue;
      _addHost(
        path,
        () => selectForCliFile(_cli, file, _cliSources, changed: false),
      );
    }
  }

  /// A file that is compiled into a program or read by a Rust test.
  bool _addMentioningRust(String path) {
    final mention = _mention(path);
    var found = false;
    for (final file in tracked) {
      if (!file.endsWith('.rs') || file.startsWith('third_party/')) continue;
      if (!mention.isWithFolderIn(read(file))) continue;
      if (file.startsWith(cliRoot)) {
        _addHost(
          path,
          () => selectForCliFile(_cli, file, _cliSources, changed: false),
        );
      } else if (file.startsWith(coreRoot)) {
        _coreReasons.add(path);
        _coreFilters.add(p.posix.basenameWithoutExtension(file));
      } else if (file.startsWith('rust/')) {
        _nativeReasons.add(path);
      } else if (file.startsWith('desktop_gpui/')) {
        _gpuiReasons.add(path);
      } else {
        continue;
      }
      found = true;
    }
    return found;
  }

  String? _packageOf(String test) =>
      _packages.where((package) => _isTestOf(package, test)).firstOrNull;

  static String _inPackage(String package, String path) =>
      package == '.' ? path : '$package/$path';

  static bool _isTestOf(String package, String file) =>
      file.startsWith(_inPackage(package, 'test/')) &&
      file.endsWith('_test.dart');

  TestPlan build() => TestPlan(
    runs: <TestRun>[..._dartRuns(), ..._rustRuns()],
    notes: _notes.toList()..sort(),
    withoutTests: _withoutTests,
  );

  Iterable<TestRun> _dartRuns() sync* {
    for (final package in _packages.toList()..sort()) {
      final all = tracked.where((file) => _isTestOf(package, file)).toSet();
      final whole = _wholePackages[package];
      final selected = <String, Set<String>>{
        for (final entry in _dart.entries)
          if (all.contains(entry.key)) entry.key: entry.value,
      };
      if (whole == null && selected.isEmpty) continue;
      final reasons =
          whole ?? <String>{for (final reasons in selected.values) ...reasons};
      final runAll =
          whole != null ||
          _alwaysWhole.contains(package) ||
          selected.length * 3 >= all.length * 2;
      yield TestRun(
        name: package == '.' ? 'classic app' : package,
        directory: package,
        reasons: reasons.toList()..sort(),
        files: runAll
            ? const <String, List<String>>{}
            : <String, List<String>>{
                for (final file in selected.keys.toList()..sort())
                  p.posix.relative(file, from: package): selected[file]!
                      .toList(),
              },
      );
    }
  }

  Iterable<TestRun> _rustRuns() sync* {
    const host = <String>[
      'test',
      '--locked',
      '-p',
      'alera-cli',
      '--features',
      'alera-cli/isolated-host-conformance',
    ];
    final hostReasons = _cliReasons.toList()..sort();
    if (_cli.everything) {
      yield TestRun(
        name: 'Host, everything',
        directory: 'rust',
        reasons: hostReasons,
        cargo: host,
      );
    } else {
      if (_cli.filters.isNotEmpty) {
        const program = <String>[...host, '--bin', 'alera'];
        yield TestRun(
          name: 'Host',
          directory: 'rust',
          reasons: hostReasons,
          cargo: <String>[...program, '--', ..._shortest(_cli.filters)],
          cargoWithoutFilters: program,
        );
      }
      if (_cli.programs.isNotEmpty) {
        yield TestRun(
          name: 'Host, as a running program',
          directory: 'rust',
          reasons: hostReasons,
          cargo: <String>[
            ...host,
            for (final program in _cli.programs.toList()..sort()) ...<String>[
              '--test',
              program,
            ],
          ],
        );
      }
    }
    if (_coreReasons.isNotEmpty) {
      final core = <String>[
        'test',
        '--locked',
        '-p',
        'alera-core',
        if (_coreLanguageNavigation) ...<String>[
          '--features',
          'language-navigation',
        ],
      ];
      yield TestRun(
        name: 'core',
        directory: 'rust',
        reasons: _coreReasons.toList()..sort(),
        cargo: _wholeCore
            ? core
            : <String>[...core, '--', ..._shortest(_coreFilters)],
        cargoWithoutFilters: core,
      );
    }
    if (_nativeReasons.isNotEmpty) {
      yield TestRun(
        name: 'native bridge',
        directory: 'rust',
        reasons: _nativeReasons.toList()..sort(),
        cargo: const <String>[
          'test',
          '--locked',
          '-p',
          'alera_native',
          '-p',
          'alera_mobile_native',
        ],
      );
    }
    if (_gpuiReasons.isNotEmpty) {
      yield TestRun(
        name: 'GPUI without a window',
        directory: 'desktop_gpui',
        reasons: _gpuiReasons.toList()..sort(),
        cargo: const <String>[
          'test',
          '--locked',
          '--no-default-features',
          '--lib',
        ],
      );
    }
    if (_hookReasons.isNotEmpty) {
      yield TestRun(
        name: 'agent hook contract',
        directory: 'scripts/agent-hook-cas-contract-tests',
        reasons: _hookReasons.toList()..sort(),
        cargo: const <String>['test', '--locked'],
      );
    }
  }

  /// Without the filters that a shorter one includes.
  static List<String> _shortest(Set<String> filters) => <String>[
    for (final filter in filters.toList()..sort())
      if (!filters.any((other) => other != filter && filter.contains(other)))
        filter,
  ];
}
