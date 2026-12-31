import 'package:alera/src/features/workbench/domain/terminal_image_paste.dart';
import 'package:alera_shared/powershell_quoting.dart';

final RegExp _terminalPathWhitespace = RegExp(r'\s');

/// The quoting the shell of a terminal understands.
enum TerminalPasteShell { cmd, powerShell, posix }

final RegExp _cmdSpecial = RegExp(r'[\s&|<>()^%,;=]');
final RegExp _powerShellSpecial = RegExp(
  '[\\s\'"\\\$`&|;<>(){}\\[\\]#@,=!^%*?~\u2018-\u201E]',
);
final RegExp _posixSpecial = RegExp(r'''[\s'"\\$`&|;<>()\[\]{}*?!#^~]''');
final RegExp _cmdPercentRun = RegExp('%+');
final RegExp _trailingBackslashes = RegExp(r'(\\*)$');

/// Formats one absolute path for pasting into a terminal PTY.
///
/// Bare path when nothing in it needs quoting, with a trailing space so
/// multiple drops concatenate cleanly. Without a [shell] (unknown, or an Agent
/// reads the text) only whitespace is POSIX single-quoted.
/// Control characters are replaced so a hostile filename cannot inject escape
/// sequences into the PTY.
String formatPathForTerminalPaste(String path, {TerminalPasteShell? shell}) {
  final sanitized = sanitizeTerminalImagePastePath(path.trim());
  if (sanitized.isEmpty) {
    return '';
  }
  final special = switch (shell) {
    .cmd => _cmdSpecial,
    .powerShell => _powerShellSpecial,
    .posix => _posixSpecial,
    null => _terminalPathWhitespace,
  };
  if (!special.hasMatch(sanitized)) {
    return '$sanitized ';
  }
  final quoted = switch (shell) {
    .cmd => _cmdPromptQuote(sanitized),
    .powerShell => powerShellSingleQuoted(sanitized),
    .posix || null => "'${sanitized.replaceAll("'", "'\\''")}'",
  };
  return '$quoted ';
}

/// cmd expands `%VAR%` inside double quotes, so each `%` goes outside them as
/// `^%`. Backslashes before a quote are doubled, or a program reads the quote
/// as text. A Windows path cannot hold a quote of its own.
String _cmdPromptQuote(String path) {
  String doubleTrailing(String part) => part.replaceFirstMapped(
    _trailingBackslashes,
    (match) => '${match[1]}${match[1]}',
  );
  final parts = path.split(_cmdPercentRun).map(doubleTrailing).toList();
  final runs = _cmdPercentRun.allMatches(path).toList();
  final quoted = StringBuffer('"${parts.first}');
  for (var index = 0; index < runs.length; index++) {
    final percents = '^%' * runs[index][0]!.length;
    quoted.write('"$percents"${parts[index + 1]}');
  }
  quoted.write('"');
  return quoted.toString();
}

String formatPathsForTerminalPaste(
  Iterable<String> paths, {
  TerminalPasteShell? shell,
}) {
  final buffer = StringBuffer();
  for (final path in paths) {
    buffer.write(formatPathForTerminalPaste(path, shell: shell));
  }
  return buffer.toString();
}
