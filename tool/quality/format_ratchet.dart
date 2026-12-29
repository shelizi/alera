import 'dart:io';

const _exceptionsPath = 'tool/quality/unformatted_files.txt';

/// Fails when a file outside the list of known exceptions is not formatted.
///
/// Formatting the whole repository at once would conflict with every open
/// branch, so files that were already unformatted are listed instead. A listed
/// file that is formatted by now is only reported: it must not turn the checks
/// red. `--prune` removes such lines, and nothing here adds one.
Future<void> main(List<String> args) async {
  final prune = args.contains('--prune');
  final positional = args.where((arg) => arg != '--prune').toList();
  final kind = positional.isEmpty ? null : positional.first;
  final paths = positional.skip(1).toList();
  if ((kind != 'dart' && kind != 'rust') || paths.isEmpty) {
    stderr.writeln(
      'Usage: dart tool/quality/format_ratchet.dart [--prune] '
      '(dart <folder>... | rust <workspace folder>)',
    );
    exitCode = 64;
    return;
  }

  final checked = kind == 'dart'
      ? await _unformattedDart(paths)
      : await _unformattedRust(paths.single);
  if (checked == null) {
    exitCode = 1;
    return;
  }

  final exceptions = _readExceptions();
  final added = checked.difference(exceptions).toList()..sort();
  final done =
      exceptions
          .where(
            (path) =>
                path.endsWith(kind == 'dart' ? '.dart' : '.rs') &&
                paths.any((folder) => path.startsWith('$folder/')) &&
                !checked.contains(path),
          )
          .toList()
        ..sort();

  if (done.isNotEmpty && prune) {
    _removeExceptions(done.toSet());
    stdout.writeln('Removed ${done.length} exception(s).');
  } else if (done.isNotEmpty) {
    stdout.writeln(
      '${done.length} listed file(s) are formatted or gone now; run this with '
      '--prune to shorten $_exceptionsPath:\n'
      '${done.map((path) => '  - $path').join('\n')}',
    );
  }
  if (added.isEmpty) {
    stdout.writeln(
      'Format ratchet passed: ${checked.length} known unformatted $kind '
      'file(s).',
    );
    return;
  }
  final command = kind == 'dart'
      ? 'dart format'
      : 'rustfmt --edition 2021 --config skip_children=true';
  stderr.writeln(
    'Format these files, one by one rather than with the whole project:\n'
    '${added.map((path) => '  $command $path').join('\n')}',
  );
  exitCode = 1;
}

Future<Set<String>?> _unformattedDart(List<String> folders) async {
  final result = await Process.run(Platform.resolvedExecutable, <String>[
    'format',
    '--output=none',
    ...folders,
  ]);
  if (result.exitCode != 0) {
    return _toolFailure('dart format', result);
  }
  return <String>{
    for (final line in '${result.stdout}'.split('\n'))
      if (line.trim().startsWith('Changed '))
        line.trim().substring('Changed '.length).replaceAll(r'\', '/'),
  };
}

Future<Set<String>?> _unformattedRust(String workspace) async {
  // From inside the folder, so its pinned toolchain is the one that runs.
  final result = await Process.run('cargo', <String>[
    'fmt',
    '--',
    '--check',
    '--files-with-diff',
  ], workingDirectory: workspace);
  final files = <String>{
    for (final line in '${result.stdout}'.split('\n'))
      if (line.trim().endsWith('.rs')) _repositoryPath(line.trim()),
  };
  // Differences are reported through the same exit code as a failure.
  if (result.exitCode != 0 && files.isEmpty) {
    return _toolFailure('cargo fmt', result);
  }
  return files;
}

Set<String>? _toolFailure(String tool, ProcessResult result) {
  stderr.writeln('$tool failed (${result.exitCode}):\n${result.stderr}');
  return null;
}

String _repositoryPath(String reported) {
  String plain(String path) {
    final text = path.replaceAll(r'\', '/');
    return text.startsWith('//?/') ? text.substring(4) : text;
  }

  final root = '${plain(Directory.current.resolveSymbolicLinksSync())}/';
  final path = plain(reported);
  final relative = path.toLowerCase().startsWith(root.toLowerCase())
      ? path.substring(root.length)
      : path;
  // A module declared through `#[path]` is reported as `terminal_host/../x.rs`
  // on Linux.
  final segments = <String>[];
  for (final segment in relative.split('/')) {
    if (segment == '..' && segments.isNotEmpty) {
      segments.removeLast();
    } else {
      segments.add(segment);
    }
  }
  return segments.join('/');
}

Set<String> _readExceptions() =>
    File(_exceptionsPath)
        .readAsLinesSync()
        .map((line) => line.trim())
        .where((line) => line.isNotEmpty && !line.startsWith('#'))
        .toSet();

void _removeExceptions(Set<String> done) {
  final file = File(_exceptionsPath);
  final kept = file.readAsLinesSync().where(
    (line) => !done.contains(line.trim()),
  );
  file.writeAsStringSync('${kept.join('\n')}\n');
}
