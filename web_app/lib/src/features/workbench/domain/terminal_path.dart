final _control = RegExp(r'[\x00-\x1f\x7f]');
final _space = RegExp(r'\s');

/// Types [path] into a terminal the way the desktop does: quoted when it has
/// spaces, and with a space behind it so that several stay apart.
String pathForTerminal(String path) {
  // A line break in a file name would run what was typed before it.
  final clean = path.replaceAll(_control, '').trim();
  if (clean.isEmpty) return '';
  return _space.hasMatch(clean)
      ? "'${clean.replaceAll("'", r"'\''")}' "
      : '$clean ';
}
