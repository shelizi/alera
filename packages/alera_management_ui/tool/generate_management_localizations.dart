// Regenerate the Flutter table from the JSON catalog shared with GPUI.
// From the package root: dart run tool/generate_management_localizations.dart
import 'dart:convert';
import 'dart:io';

String literal(String value) =>
    "'${value.replaceAll(r'\', r'\\').replaceAll("'", r"\'").replaceAll(r'$', r'\$').replaceAll('\r', r'\r').replaceAll('\n', r'\n').replaceAll('\t', r'\t')}'";

void main() {
  final root = Platform.script.resolve('../');
  final catalog = File.fromUri(root.resolve('l10n/management_strings.json'));
  final output = File.fromUri(root.resolve('lib/src/management_strings.dart'));
  final entries =
      jsonDecode(catalog.readAsStringSync()) as Map<String, dynamic>;
  final placeholder = RegExp(r'\{([a-zA-Z][a-zA-Z0-9]*)\}');
  String names(String text) =>
      (placeholder.allMatches(text).map((m) => m.group(1)!).toList()..sort())
          .join(',');
  final generated = StringBuffer(
    '// Generated from l10n/management_strings.json; keep the catalogs in sync.\n'
    'const managementStrings = <String, List<String>>{\n',
  );
  for (final entry in entries.entries) {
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
  if (exitCode == 0)
    stdout.writeln(
      'Generated ${entries.length} management translation entries.',
    );
}
