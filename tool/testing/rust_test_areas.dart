import 'package:path/path.dart' as p;

const cliRoot = 'rust/alera-cli/';
const coreRoot = 'rust/alera-core/';

/// The tests of the Host that a change can reach.
///
/// Rust does not tell which test uses which file: most of the Host is one
/// type with methods in many files. So files belong to areas that are run
/// together, and a file of no area runs everything.
final class RustSelection {
  bool everything = false;
  final filters = <String>{};
  final programs = <String>{};

  bool get isEmpty => !everything && filters.isEmpty && programs.isEmpty;
}

final class const _Area(
  final RegExp files,
  final List<String> filters, [
  final List<String> programs = const <String>[],
]);

/// The first match counts. Paths are below `rust/alera-cli/src/`.
final _areas = <_Area>[
  // What every client sees, or what decides who owns the runtime folder.
  _Area(
    RegExp(
      r'(^|/)(main|cli|protocol|control_file|frame_codec|mod|server|server_runner|actor|exports|requests|host_status|host_capabilities)\.rs$',
    ),
    const <String>[],
  ),
  _Area(
    RegExp(
      r'^terminal_host/session|^pty_|/(terminal_|output_|deferred_|wire_)',
    ),
    const <String>[
      'terminal_host::session',
      'terminal_',
      'output_',
      'deferred_',
    ],
    const <String>[
      'terminal_host_conformance',
      'terminal_host_headless_runtime',
      'orchestration_review_regressions',
    ],
  ),
  _Area(
    RegExp(
      r'^terminal_host/orchestration|(^|/)(orchestration|coordinator|dispatch)_',
    ),
    const <String>['orchestration', 'coordinator', 'dispatch'],
    const <String>[
      'orchestration_conformance',
      'orchestration_review_regressions',
    ],
  ),
  // The chat, the Bots and the lead change each other's state.
  _Area(
    RegExp(
      r'^(management_|bot_|lead_)|/(room|bot|lead|management|mcp|resumed|continued)_|^mcp',
    ),
    const <String>[
      'room_',
      'bot_',
      'lead_',
      'management',
      'mcp',
      'resumed_',
      'continued_',
    ],
  ),
  _Area(RegExp(r'(^|/)mobile_'), const <String>['mobile_']),
  _Area(
    RegExp(r'^agent_|/(agent|claude|codex|vibe|cursor|grok)_'),
    const <String>['agent_', 'claude_', 'codex_', 'vibe_', 'grok_'],
    const <String>['agent_profile_cli_conformance'],
  ),
  _Area(
    RegExp(r'^managed_workspace|/(managed_workspace|workspace)_|^worktree_'),
    const <String>['workspace', 'worktree'],
    const <String>['terminal_host_conformance'],
  ),
  _Area(
    RegExp(r'/(account|alera_account)|^alera_account|^terminal_host/relay_'),
    const <String>['account', 'relay_', 'mobile_'],
  ),
  _Area(
    RegExp(r'^terminal_host/history_|^terminal_host/resources|/resource_'),
    const <String>['history_', 'resource'],
  ),
];

final _modulePath = RegExp(
  r'#\[path\s*=\s*"([^"]+)"\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)',
);

/// The module names of [file], from its own name and from `#[path]` lines.
Set<String> moduleNames(String file, Map<String, String> sources) {
  final base = p.posix.basename(file);
  return <String>{
    _moduleName(file),
    for (final MapEntry(key: owner, value: source) in sources.entries)
      if (source.contains(base))
        for (final match in _modulePath.allMatches(source))
          if (p.posix.basename(match[1]!) == base)
            // Half of all modules have one called `tests`.
            match[2] == 'tests' ? '${_moduleName(owner)}::tests' : match[2]!,
  };
}

String _moduleName(String file) => p.posix.basenameWithoutExtension(
  p.posix.basename(file) == 'mod.rs' ? p.posix.dirname(file) : file,
);

/// Adds what [file] of the Host needs. A file that was not [changed] itself,
/// but uses a changed one, adds only itself when it is in no area.
void selectForCliFile(
  RustSelection selection,
  String file,
  Map<String, String> sources, {
  required bool changed,
}) {
  final path = file.substring(cliRoot.length);
  if (path.startsWith('tests/')) {
    final parts = path.split('/');
    final program = p.posix.basenameWithoutExtension(parts[1]);
    if (sources.containsKey('${cliRoot}tests/$program.rs')) {
      selection.programs.add(program);
    } else {
      // A helper of all programs.
      for (final other in sources.keys) {
        if (p.posix.dirname(other) == '${cliRoot}tests') {
          selection.programs.add(p.posix.basenameWithoutExtension(other));
        }
      }
    }
    return;
  }
  if (!path.startsWith('src/') || !path.endsWith('.rs')) {
    // The manifest, the build script, or data compiled into the program.
    selection.everything |= changed;
    return;
  }
  final source = path.substring('src/'.length);
  final area = _areas.where((area) => area.files.hasMatch(source)).firstOrNull;
  final names = moduleNames(file, sources);
  if (area == null || area.filters.isEmpty) {
    if (changed) {
      selection.everything = true;
    } else {
      selection.filters.addAll(names.map((name) => '$name::'));
    }
    return;
  }
  selection.filters.addAll(area.filters);
  selection.filters.addAll(names);
  selection.programs.addAll(area.programs);
}

final _publicName = RegExp(
  r'^\s*pub(?:\([^)]*\))?\s+(?:(?:async|unsafe|const)\s+)*(?:fn|struct|enum|trait|const|static|type)\s+(\w+)',
  multiLine: true,
);

final _word = RegExp(r'\w+');

/// The names in each source, to search many times.
Map<String, Set<String>> namesOf(Map<String, String> sources) =>
    <String, Set<String>>{
      for (final entry in sources.entries)
        entry.key: <String>{
          for (final match in _word.allMatches(entry.value)) match[0]!,
        },
    };

/// Files among [candidates] that use a public name of the core file [source].
Set<String> usersOfPublicNames(
  String source,
  Map<String, Set<String>> candidates,
) {
  final names = <String>{
    for (final match in _publicName.allMatches(source)) match[1]!,
    // Names many types have say nothing about this file.
  }..removeAll(const <String>{'new', 'open', 'default', 'parse', 'pool'});
  return <String>{
    for (final entry in candidates.entries)
      if (names.any(entry.value.contains)) entry.key,
  };
}
