import 'dart:io';

/// Fails when the Runtime Host changed since its version was last raised.
///
/// The rules for choosing the next version are in AGENTS.md under
/// "Runtime Host Version". Needs the history back to the last version change.
const _manifest = 'rust/alera-cli/Cargo.toml';
const _sources = <String>[
  'rust/alera-cli/src',
  'rust/alera-cli/build.rs',
  'rust/alera-core/src',
  // Compiled into the Host and the cloud.
  'cloud/src/mcp_public/external_mcp_tools.json',
];

void main() {
  final version = _versionIn(File(_manifest).readAsStringSync());
  if (version == null) {
    _fail('No version was found in $_manifest.');
  }
  final committed = _versionIn(_git(['show', 'HEAD:$_manifest']));
  if (committed != version) {
    if (committed != null && !isHigherHostVersion(version, committed)) {
      _fail('Runtime Host $version is not above $committed.');
    }
    stdout.writeln('Runtime Host $version (was $committed).');
    return;
  }
  final raised = _git([
    'log',
    '-1',
    '--format=%H',
    '-G^version = ',
    '--',
    _manifest,
  ]).trim();
  if (raised.isEmpty) {
    _fail('The commit that set version $version is not in this checkout.');
  }
  final changed = <String>[
    ..._git(['diff', '--name-only', raised, '--', ..._sources]).split('\n'),
    ..._git(['ls-files', '--others', '--exclude-standard', '--', ..._sources])
        .split('\n'),
  ].where(shipsInRuntimeHost).toList();
  if (changed.isNotEmpty) {
    _fail(
      'The Runtime Host changed since $version. Raise the version in '
      '$_manifest and rust/Cargo.lock (see "Runtime Host Version" in '
      'AGENTS.md):\n${changed.take(20).map((path) => '  $path').join('\n')}',
    );
  }
  stdout.writeln('Runtime Host $version is up to date.');
}

/// Tests are not part of the program.
bool shipsInRuntimeHost(String path) =>
    path.isNotEmpty &&
    !path.contains('/tests/') &&
    !RegExp(r'(^|[/_])tests?(_\w+)?\.rs$').hasMatch(path);

bool isHigherHostVersion(String next, String previous) {
  final a = next.split('.').map(int.parse).toList();
  final b = previous.split('.').map(int.parse).toList();
  for (var i = 0; i < 3; i++) {
    if (a[i] != b[i]) return a[i] > b[i];
  }
  return false;
}

String? _versionIn(String manifest) => RegExp(
  r'^version = "(\d+\.\d+\.\d+)"',
  multiLine: true,
).firstMatch(manifest)?[1];

String _git(List<String> arguments) {
  final result = Process.runSync('git', arguments);
  if (result.exitCode != 0) {
    _fail('git ${arguments.first} failed: ${result.stderr}');
  }
  return result.stdout as String;
}

Never _fail(String message) {
  stderr.writeln(message);
  exit(1);
}
