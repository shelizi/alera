import 'package:alera/src/shared/infra/files/path_identity.dart';
import 'package:path/path.dart' as p;

final RegExp _controlCharacter = RegExp(r'[\x00-\x1f\x7f]');
final RegExp _windowsDrivePath = RegExp(r'^[A-Za-z]:\\');
final RegExp _windowsSharePath = RegExp(r'^\\\\[^\\]+\\[^\\]+');

/// The absolute path a Quick Open query names, or null for an ordinary file
/// search. Accepts the quotes of Windows "Copy as path" and `file://` links.
String? quickOpenAbsolutePath(String query, {p.Context? pathContext}) {
  final context = pathContext ?? p.context;
  final windows = context.style == p.Style.windows;
  final text = _unquoted(query);
  if (!text.toLowerCase().startsWith('file://')) {
    return _absolutePath(text, context);
  }
  try {
    final path = Uri.parse(text).toFilePath(windows: windows);
    return _absolutePath(path, context);
  } on FormatException {
    return null;
  } on UnsupportedError {
    return null;
    // Documented for toFilePath, but no link is known to reach it.
    // coverage:ignore-start
  } on ArgumentError {
    return null;
  }
  // coverage:ignore-end
}

String _unquoted(String query) {
  final text = query.trim();
  for (final quote in const <String>['"', "'"]) {
    if (text.length > 1 && text.startsWith(quote) && text.endsWith(quote)) {
      return text.substring(1, text.length - 1).trim();
    }
  }
  return text;
}

String? _absolutePath(String text, p.Context context) {
  if (_controlCharacter.hasMatch(text)) {
    return null;
  }
  if (context.style != p.Style.windows) {
    return text.startsWith('/') ? text : null;
  }
  final path = withoutWindowsPathPrefix(
    text.replaceAll('/', r'\'),
    pathContext: context,
  );
  if (hasUnresolvedWindowsPathPrefix(path, pathContext: context)) {
    return null;
  }
  return _windowsDrivePath.hasMatch(path) || _windowsSharePath.hasMatch(path)
      ? path
      : null;
}
