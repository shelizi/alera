/// The text of a PowerShell single-quoted string, without the quotes around it.
///
/// PowerShell also ends such a string at U+2018, U+2019, U+201A and U+201B.
/// Each of them, doubled like `'`, stands for itself, so nothing is changed.
/// The Host has the same rule in `alera-core/src/process_shell.rs`.
String powerShellSingleQuoteEscaped(String value) => value.replaceAllMapped(
  _powerShellSingleQuotes,
  (match) => '${match[0]}${match[0]}',
);

/// [value] as one PowerShell argument, taken literally.
String powerShellSingleQuoted(String value) =>
    "'${powerShellSingleQuoteEscaped(value)}'";

final _powerShellSingleQuotes = RegExp("['\u2018\u2019\u201A\u201B]");
