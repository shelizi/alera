// Regenerate the phone's string table from the JSON catalogs in l10n/.
// From mobile/: dart run tool/generate_mobile_localizations.dart
import 'dart:convert';
import 'dart:io';

String literal(String value) =>
    "'${value.replaceAll(r'\', r'\\').replaceAll("'", r"\'").replaceAll(r'$', r'\$').replaceAll('\r', r'\r').replaceAll('\n', r'\n').replaceAll('\t', r'\t')}'";

/// A sentence may be in one file only, once, and each file stays sorted, so
/// that two branches seldom add at the same place.
Map<String, dynamic> readCatalogs(Directory folder) {
  final files =
      folder
          .listSync()
          .whereType<File>()
          .where((file) => file.path.endsWith('.json'))
          .toList()
        ..sort((a, b) => a.path.compareTo(b.path));
  final all = <String, dynamic>{};
  final seen = <String>{};
  for (final file in files) {
    String? last;
    // The reviver sees every key, also one that the map would drop.
    final entries = jsonDecode(
      file.readAsStringSync(),
      reviver: (key, value) {
        if (key is String) {
          if (!seen.add(key)) {
            throw FormatException('Twice: $key (${file.path})');
          }
          if (last != null && last!.compareTo(key) > 0) {
            throw FormatException('Not sorted: $key (${file.path})');
          }
          last = key;
        }
        return value;
      },
    ) as Map<String, dynamic>;
    all.addAll(entries);
  }
  return all;
}

void main() {
  final root = Platform.script.resolve('../');
  final output = File.fromUri(
    root.resolve('lib/src/app/localization/mobile_strings.dart'),
  );
  final entries = readCatalogs(
    Directory.fromUri(root.resolve('l10n/mobile_strings/')),
  );
  final placeholder = RegExp(r'\{([a-zA-Z][a-zA-Z0-9]*)\}');
  String names(String text) =>
      (placeholder.allMatches(text).map((m) => m.group(1)!).toList()..sort())
          .join(',');
  final generated = StringBuffer(
    '// Generated from l10n/mobile_strings/; do not edit or merge by hand.\n'
    '// English keys, values ordered zh-TW, zh-CN, ja-JP.\n'
    'const mobileStrings = <String, List<String>>{\n',
  );
  // One order for all files, so that where a sentence lives changes nothing.
  for (final entry
      in entries.entries.toList()..sort((a, b) => a.key.compareTo(b.key))) {
    final values = entry.value;
    if (values is! List ||
        values.length != 3 ||
        values.any(
          (value) =>
              value is! String ||
              value.trim().isEmpty ||
              names(value) != names(entry.key),
        )) {
      throw FormatException(
        'Invalid translations or placeholders: ${entry.key}',
      );
    }
    generated.writeln(
      '  ${literal(entry.key)}: [${values.cast<String>().map(literal).join(', ')}],',
    );
  }
  generated.writeln('};');
  output.writeAsStringSync(generated.toString());
  final result = Process.runSync(Platform.resolvedExecutable, [
    'format',
    output.path,
  ]);
  stdout.write(result.stdout);
  stderr.write(result.stderr);
  exitCode = result.exitCode;
  if (exitCode == 0) {
    stdout.writeln('Generated ${entries.length} mobile translation entries.');
  }
}
