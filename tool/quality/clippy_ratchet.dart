import 'dart:convert';
import 'dart:io';

const _baselinePath = 'tool/quality/clippy_baseline.txt';

/// Rejects Clippy and compiler warnings beyond the ones known per file.
///
/// The checks did not run for some weeks, so the code holds warnings that
/// `-D warnings` would refuse at once. Fixing all of them together would touch
/// files of every open branch. The counts can only go down: more warnings of a
/// lint in a file fail, fewer are only reported.
///
/// Reads the JSON messages of
/// `cargo clippy --keep-going --message-format=json` from standard input. A
/// piped command keeps its own exit code only with `set -o pipefail`.
Future<void> main(List<String> args) async {
  if (args.length == 1 && args.single == '--self-test') {
    _selfTest();
    return;
  }
  if (args.isNotEmpty) {
    stderr.writeln(
      'Usage: cargo clippy ... --message-format=json | '
      'dart tool/quality/clippy_ratchet.dart',
    );
    exitCode = 64;
    return;
  }
  final found = _collect(
    await stdin
        .transform(const Utf8Decoder(allowMalformed: true))
        .transform(const LineSplitter())
        .toList(),
  );
  if (!found.complete) {
    stderr.writeln('Clippy did not finish; its output has no build result.');
    exitCode = 1;
    return;
  }
  final baseline = _parseBaseline(File(_baselinePath).readAsLinesSync());
  final failures = <String>[];
  for (final entry in found.warnings.entries) {
    final known = baseline[entry.key] ?? 0;
    if (entry.value.length <= known) continue;
    failures.add(
      '${entry.key}: ${entry.value.length}, known $known\n'
      '${entry.value.join('\n')}',
    );
  }
  final fewer = <String>[
    for (final entry in baseline.entries)
      if ((found.warnings[entry.key]?.length ?? 0) < entry.value)
        '${entry.key} ${found.warnings[entry.key]?.length ?? 0}',
  ];
  if (fewer.isNotEmpty) {
    stdout.writeln(
      'Fewer warnings than listed in $_baselinePath. Lower these counts, '
      'unless the code belongs to another platform:\n'
      '${fewer.map((line) => '  $line').join('\n')}',
    );
  }
  if (failures.isNotEmpty || found.errors.isNotEmpty) {
    stderr.writeln('New Clippy findings:');
    found.errors.followedBy(failures).forEach(stderr.writeln);
    exitCode = 1;
    return;
  }
  stdout.writeln(
    'Clippy ratchet passed: ${found.warnings.length} known file and lint '
    'pair(s).',
  );
}

class _Findings {
  final Map<String, Set<String>> warnings = <String, Set<String>>{};
  final Set<String> errors = <String>{};
  bool complete = false;
}

_Findings _collect(Iterable<String> lines) {
  final findings = _Findings();
  for (final line in lines) {
    if (!line.startsWith('{')) continue;
    final entry = jsonDecode(line) as Map<String, Object?>;
    if (entry['reason'] == 'build-finished') {
      findings.complete = true;
      if (entry['success'] != true) findings.errors.add('The build failed.');
    }
    if (entry['reason'] != 'compiler-message') continue;
    final message = entry['message']! as Map<String, Object?>;
    final rendered = '${message['rendered']}';
    if (message['level'] == 'error') {
      findings.errors.add(rendered);
      continue;
    }
    final spans = (message['spans']! as List<Object?>)
        .cast<Map<String, Object?>>()
        .where((span) => span['is_primary'] == true);
    // A summary such as "20 warnings emitted" has no place in the code.
    if (message['level'] != 'warning' || spans.isEmpty) continue;
    final span = _ownPlace(spans.first);
    final code = (message['code'] as Map<String, Object?>?)?['code'];
    final file = '${span['file_name']}'.replaceAll(r'\', '/');
    // The library and its tests report the same place twice.
    findings.warnings
        .putIfAbsent('$file ${code ?? 'warning'}', () => <String>{})
        .add('$file:${span['line_start']}:${span['column_start']}');
  }
  return findings;
}

/// The place in the workspace, not the one inside a macro of the toolchain.
Map<String, Object?> _ownPlace(Map<String, Object?> span) {
  var place = span;
  while (RegExp(r'^([/\\]|[A-Za-z]:)').hasMatch('${place['file_name']}')) {
    final expansion = place['expansion'] as Map<String, Object?>?;
    if (expansion == null) break;
    place = expansion['span']! as Map<String, Object?>;
  }
  return place;
}

Map<String, int> _parseBaseline(Iterable<String> lines) => <String, int>{
  for (final line in lines.map((line) => line.trim()))
    if (line.isNotEmpty && !line.startsWith('#'))
      line.substring(0, line.lastIndexOf(' ')): int.parse(
        line.substring(line.lastIndexOf(' ') + 1),
      ),
};

void _selfTest() {
  String warning(int line, {String level = 'warning'}) => jsonEncode({
    'reason': 'compiler-message',
    'message': {
      'level': level,
      'rendered': 'text',
      'code': {'code': 'clippy::sample'},
      'spans': [
        {
          'is_primary': true,
          'file_name': r'src\a.rs',
          'line_start': line,
          'column_start': 1,
        },
      ],
    },
  });
  const finished = '{"reason":"build-finished","success":true}';
  final twice = _collect([warning(1), warning(1), warning(2), finished]);
  final failed = _collect(['{"reason":"build-finished","success":false}']);
  final baseline = _parseBaseline(['# note', '', 'src/a.rs clippy::sample 2']);
  if (twice.warnings['src/a.rs clippy::sample']?.length != 2 ||
      !twice.complete ||
      twice.errors.isNotEmpty ||
      _collect([warning(1)]).complete ||
      _collect([warning(1, level: 'error'), finished]).errors.isEmpty ||
      failed.errors.isEmpty ||
      baseline['src/a.rs clippy::sample'] != 2) {
    stderr.writeln('Clippy ratchet self-test failed');
    exitCode = 1;
    return;
  }
  stdout.writeln('Clippy ratchet self-test passed');
}
