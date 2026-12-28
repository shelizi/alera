/// A path as it is typed or pasted to open a file, maybe with a line.
class const TypedPath({
  /// With `/` between its parts, also when it came from Windows.
  required final String path,
  final int? line,
}) {
  static final _withLine = RegExp(r'^(.+?)(?::(\d+))?(?::\d+)?$');
  static final _drive = RegExp(r'^[A-Za-z]:(/|$)');

  /// Null when there is nothing to open.
  static TypedPath? parse(String text) {
    var typed = text.trim();
    for (final quote in const ['"', "'", '`']) {
      if (typed.length > 1 && typed.startsWith(quote)) {
        typed = typed.substring(1).split(quote).first;
      }
    }
    final match = _withLine.firstMatch(typed);
    if (match == null) return null;
    return .new(
      path: _tidy(match[1]!),
      line: match[2] == null ? null : int.tryParse(match[2]!),
    );
  }

  bool get isWhole => path.startsWith('/') || _drive.hasMatch(path);

  /// This path inside [folder], or null when it is somewhere else.
  String? within(String folder) {
    final root = _tidy(folder);
    // Windows does not tell capital letters from small ones.
    final windows = _drive.hasMatch(root) || root.startsWith('//');
    String compared(String path) => windows ? path.toLowerCase() : path;
    final prefix = root.endsWith('/') ? root : '$root/';
    return compared(path).startsWith(compared(prefix)) &&
            path.length > prefix.length
        ? path.substring(prefix.length)
        : null;
  }

  /// One spelling of a path: no `\`, `\\?\`, `.`, `..` or doubled `/`.
  static String _tidy(String path) {
    var text = path.replaceAll(r'\', '/');
    if (text.startsWith('//?/UNC/')) text = '//${text.substring(8)}';
    if (text.startsWith('//?/')) text = text.substring(4);
    final start = text.startsWith('//')
        ? '//'
        : text.startsWith('/')
        ? '/'
        : '';
    final parts = <String>[];
    for (final part in text.split('/')) {
      if (part.isEmpty || part == '.') continue;
      if (part == '..') {
        if (parts.isNotEmpty) parts.removeLast();
      } else {
        parts.add(part);
      }
    }
    return '$start${parts.join('/')}';
  }
}
