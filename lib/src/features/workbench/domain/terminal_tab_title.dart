/// Windows gives a console the full path of its program as the title until the
/// program sets one.
final RegExp _programPath = RegExp(
  r'^(?:[a-zA-Z]:[\\/]|\\\\).*\.(?:exe|cmd|bat|com)$',
  caseSensitive: false,
);

/// The title a terminal tab shows for [title]: only the file name when it is
/// the path of a program, and otherwise unchanged.
String shownTerminalTitle(String title) => _programPath.hasMatch(title)
    ? title.substring(title.lastIndexOf(RegExp(r'[\\/]')) + 1)
    : title;
