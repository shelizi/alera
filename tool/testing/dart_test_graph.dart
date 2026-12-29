import 'package:path/path.dart' as p;

/// A tracked file by its path below the repository, with `/` as separator.
typedef ReadSource = String Function(String path);

final _directive = RegExp(
  r'''^\s*(?:import|export|part)\s+['"]([^'"]+)['"]([^;]*);''',
  multiLine: true,
);
final _conditionalUri = RegExp(r'''if\s*\([^)]*\)\s*['"]([^'"]+)['"]''');
final _readFolder = RegExp(r'''\bDirectory\(\s*['"]([^'"$]+)['"]''');
final _packageName = RegExp(r'^name:\s*(\S+)', multiLine: true);

/// Which Dart files use which, over all packages of the repository.
final class DartTestGraph {
  new(Iterable<String> files, this._read)
    : files = <String>{
        for (final file in files)
          if (file.endsWith('.dart') && !_isForeign(file)) file,
      } {
    for (final file in files) {
      if (p.posix.basename(file) != 'pubspec.yaml' || _isForeign(file)) {
        continue;
      }
      final name = _packageName.firstMatch(_read(file))?[1];
      if (name != null) {
        _libraries[name] = p.posix.join(p.posix.dirname(file), 'lib');
      }
    }
    for (final file in this.files) {
      final source = _read(file);
      _sources[file] = source;
      for (final match in _directive.allMatches(source)) {
        _addUse(file, match[1]!);
        for (final other in _conditionalUri.allMatches(match[2]!)) {
          _addUse(file, other[1]!);
        }
      }
    }
  }

  final Set<String> files;
  final ReadSource _read;
  final _libraries = <String, String>{};
  final _sources = <String, String>{};
  final _users = <String, Set<String>>{};

  static bool _isForeign(String file) =>
      file.startsWith('third_party/') || file.startsWith('reference_projects/');

  void _addUse(String user, String uri) {
    final String target;
    if (uri.startsWith('package:')) {
      final slash = uri.indexOf('/');
      if (slash < 0) return;
      final library = _libraries[uri.substring('package:'.length, slash)];
      if (library == null) return;
      target = p.posix.normalize(
        p.posix.join(library, uri.substring(slash + 1)),
      );
    } else if (uri.contains(':')) {
      return;
    } else {
      target = p.posix.normalize(p.posix.join(p.posix.dirname(user), uri));
    }
    (_users[target] ??= <String>{}).add(user);
  }

  /// [changed] and everything that uses it, however far away. Removed files
  /// count too, but are not returned.
  Set<String> affectedBy(Iterable<String> changed) {
    final affected = <String>{...changed};
    final open = affected.toList();
    while (open.isNotEmpty) {
      for (final user in _users[open.removeLast()] ?? const <String>{}) {
        if (affected.add(user)) open.add(user);
      }
    }
    return affected.intersection(files);
  }

  /// The files that name [changed], as tests do that read a script or a
  /// workflow. An import does not show this.
  Set<String> mentioning(FileMention changed, {required bool testsOnly}) =>
      <String>{
        for (final MapEntry(key: file, value: source) in _sources.entries)
          if (file != changed.path)
            if (isInTestFolder(file)
                ? changed.isIn(source)
                : !testsOnly && changed.isWithFolderIn(source))
              file,
      };

  /// Tests that go through a whole folder with [changed] in it, such as those
  /// that look for forbidden calls in all of `lib`. Tests run in the folder of
  /// their package.
  Set<String> testsReadingFolderOf(String changed, List<String> packages) =>
      <String>{
        for (final package in packages)
          for (final MapEntry(key: file, value: source) in _sources.entries)
            if (file.startsWith(package == '.' ? 'test/' : '$package/test/'))
              for (final match in _readFolder.allMatches(source))
                if (p.posix.isWithin(
                  p.posix.normalize(p.posix.join(package, match[1])),
                  changed,
                ))
                  file,
      };
}

/// How another file names the file at [path].
final class FileMention {
  /// [isCommon] is for a name like `main.rs`, which says nothing alone.
  new(this.path, {required this.isCommon})
    : _name = p.posix.basename(path),
      _alone = RegExp(
        '(?<![\\w.-])${RegExp.escape(p.posix.basename(path))}(?![\\w-])',
      ),
      _withFolder = RegExp(
        '(?<![\\w.-])${RegExp.escape(p.posix.basename(p.posix.dirname(path)))}'
        // One text, or the parts given to a join.
        '[/\\\\\'", \n]+'
        '${RegExp.escape(p.posix.basename(path))}(?![\\w-])',
      );

  final String path;
  final bool isCommon;
  final String _name;
  final RegExp _alone;
  final RegExp _withFolder;

  bool isWithFolderIn(String source) =>
      source.contains(_name) && _withFolder.hasMatch(source);

  bool isIn(String source) => isCommon
      ? isWithFolderIn(source)
      : source.contains(_name) && _alone.hasMatch(source);
}

bool isInTestFolder(String path) =>
    path.startsWith('test/') || path.contains('/test/');
