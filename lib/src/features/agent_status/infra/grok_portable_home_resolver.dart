import 'dart:io';

import 'package:alera/src/shared/infra/files/path_identity.dart';
import 'package:path/path.dart' as p;

List<String> resolveGrokHomes({
  required String homeDirectory,
  required Map<String, String> environment,
  required bool windows,
  String? configuredExecutablePath,
}) {
  final context = p.Context(style: windows ? p.Style.windows : p.Style.posix);
  final homes = <String>[];
  final configuredHome = _environmentValue(environment, 'GROK_HOME', windows);
  if (configuredHome != null) {
    homes.add(_expandHome(configuredHome, homeDirectory, context));
  }
  final launchers = _launchers(
    environment: environment,
    windows: windows,
    configuredExecutablePath: configuredExecutablePath,
    context: context,
  ).toList(growable: false);
  var hasNonPortableLauncher = false;
  for (final launcher in launchers) {
    final portableHome = _portableHomeFromLauncher(launcher, context);
    if (portableHome != null) {
      homes.add(portableHome);
    } else if (_isGrokLauncher(launcher, context)) {
      hasNonPortableLauncher = true;
    }
  }
  if (configuredHome == null && (hasNonPortableLauncher || homes.isEmpty)) {
    homes.add(context.join(homeDirectory, '.grok'));
  }
  final unique = <String>[];
  for (final home in homes) {
    if (!unique.any(
      (existing) => isSamePath(existing, home, pathContext: context),
    )) {
      unique.add(home);
    }
  }
  return List<String>.unmodifiable(unique);
}

String resolveGrokHome({
  required String homeDirectory,
  required Map<String, String> environment,
  required bool windows,
  String? configuredExecutablePath,
}) {
  final context = p.Context(style: windows ? p.Style.windows : p.Style.posix);
  final configuredHome = _environmentValue(environment, 'GROK_HOME', windows);
  if (configuredHome != null) {
    return _expandHome(configuredHome, homeDirectory, context);
  }
  final configuredLauncher = configuredExecutablePath?.trim();
  if (configuredLauncher != null &&
      configuredLauncher.isNotEmpty &&
      _isGrokLauncher(configuredLauncher, context)) {
    return _portableHomeFromLauncher(configuredLauncher, context) ??
        context.join(homeDirectory, '.grok');
  }
  for (final launcher in _launchers(
    environment: environment,
    windows: windows,
    configuredExecutablePath: null,
    context: context,
  )) {
    return _portableHomeFromLauncher(launcher, context) ??
        context.join(homeDirectory, '.grok');
  }
  return context.join(homeDirectory, '.grok');
}

String? _environmentValue(
  Map<String, String> environment,
  String name,
  bool windows,
) {
  for (final entry in environment.entries) {
    if ((windows
            ? entry.key.toLowerCase() == name.toLowerCase()
            : entry.key == name) &&
        entry.value.trim().isNotEmpty) {
      return entry.value.trim();
    }
  }
  return null;
}

bool _isGrokLauncher(String launcher, p.Context context) {
  final basename = context.basename(launcher).toLowerCase();
  return const <String>{
        'grok',
        'grok.exe',
        'grok.cmd',
        'grok.bat',
      }.contains(basename) &&
      File(launcher).existsSync();
}

String _expandHome(String value, String home, p.Context context) {
  if (value == '~') return home;
  if (value.startsWith('~/') || value.startsWith(r'~\')) {
    return context.join(home, value.substring(2));
  }
  return value;
}

Iterable<String> _launchers({
  required Map<String, String> environment,
  required bool windows,
  required String? configuredExecutablePath,
  required p.Context context,
}) sync* {
  if (configuredExecutablePath != null &&
      configuredExecutablePath.trim().isNotEmpty) {
    yield configuredExecutablePath.trim();
  }
  final path = _environmentValue(environment, 'PATH', windows);
  if (path == null) return;
  final extensions = windows
      ? (_environmentValue(environment, 'PATHEXT', true) ??
                '.COM;.EXE;.BAT;.CMD')
            .split(';')
            .where(
              (extension) => const <String>{
                '.exe',
                '.bat',
                '.cmd',
              }.contains(extension.toLowerCase()),
            )
      : const <String>[''];
  for (final directory in path.split(
    context.style == p.Style.windows ? ';' : ':',
  )) {
    final trimmed = directory.trim().replaceAll(RegExp(r'^"|"$'), '');
    if (trimmed.isEmpty) continue;
    for (final extension in extensions) {
      final candidate = context.join(trimmed, 'grok$extension');
      if (File(candidate).existsSync()) {
        yield candidate;
        return;
      }
    }
  }
}

String? _portableHomeFromLauncher(String launcher, p.Context context) {
  if (context.style != p.Style.windows) return null;
  launcher = withoutWindowsPathPrefix(launcher, pathContext: context);
  if (!context.isAbsolute(launcher) ||
      launcher.startsWith(r'\\') ||
      launcher.startsWith('//')) {
    return null;
  }
  final file = File(launcher);
  if (!file.existsSync()) return null;
  try {
    if (file.lengthSync() > 8192) return null;
  } catch (_) {
    return null;
  }
  var wrapper = launcher;
  final extension = context.extension(wrapper).toLowerCase();
  if (extension == '.cmd' || extension == '.bat') {
    late final List<String> lines;
    try {
      lines = file
          .readAsLinesSync()
          .map((line) => line.trim())
          .where((line) => line.isNotEmpty)
          .toList();
    } catch (_) {
      return null;
    }
    if (lines.length == 1) {
      wrapper = _redirectTarget(lines.single) ?? wrapper;
    } else if (lines.length == 2 &&
        lines.first.toLowerCase().startsWith('@rem ')) {
      final target = _redirectTarget(lines.last);
      if (target == null ||
          lines.first.toLowerCase() != '@rem $target'.toLowerCase()) {
        return null;
      }
      wrapper = target;
    }
  }
  if (!context.isAbsolute(wrapper) ||
      wrapper.startsWith(r'\\') ||
      wrapper.startsWith('//') ||
      wrapper.contains(RegExp(r'[%!"\r\n]'))) {
    return null;
  }
  final directory = context.dirname(wrapper);
  final package = context.basename(directory).toLowerCase() == 'bin'
      ? context.dirname(directory)
      : directory;
  if (context.basename(context.dirname(package)).toLowerCase() !=
      'grok_portable') {
    return null;
  }
  if (const <String>{
    '.cmd',
    '.bat',
  }.contains(context.extension(wrapper).toLowerCase())) {
    final wrapperFile = File(wrapper);
    if (!wrapperFile.existsSync()) return null;
    late final List<String> wrapperLines;
    try {
      if (wrapperFile.lengthSync() > 8192) return null;
      wrapperLines = wrapperFile
          .readAsLinesSync()
          .map((line) => line.trim())
          .where((line) => line.isNotEmpty)
          .toList();
    } catch (_) {
      return null;
    }
    if (!_matchesScriptLines(wrapperLines, const <String>[
          '@echo off',
          'setlocal',
          'call "%~dp0_grok-env.cmd"',
          '"%GROK_PORTABLE_ROOT%\\grok.exe" %*',
          'exit /b %ERRORLEVEL%',
        ]) &&
        // Newer packages run the copy that Grok updated inside its own home.
        !_matchesScriptLines(wrapperLines, const <String>[
          '@echo off',
          'setlocal',
          'call "%~dp0_grok-env.cmd"',
          'set "GROK_EXE=%GROK_PORTABLE_ROOT%\\grok.exe"',
          'if exist "%USERPROFILE%\\.grok\\bin\\grok.exe" set "GROK_EXE=%USERPROFILE%\\.grok\\bin\\grok.exe"',
          '"%GROK_EXE%" %*',
          'exit /b %ERRORLEVEL%',
        ])) {
      return null;
    }
  }
  final packageExe = File(context.join(package, 'grok.exe'));
  final helper = File(context.join(package, 'bin', '_grok-env.cmd'));
  if (!packageExe.existsSync() || !helper.existsSync()) {
    return null;
  }
  late final List<String> helperLines;
  try {
    if (helper.lengthSync() > 8192) return null;
    helperLines = helper
        .readAsLinesSync()
        .map((line) => line.trim())
        .where((line) => line.isNotEmpty)
        .toList();
  } catch (_) {
    return null;
  }
  if (!_matchesScriptLines(
    helperLines,
    const <String>[
      '@echo off',
      'set "GROK_PORTABLE_ROOT=%~dp0.."',
      'for %%I in ("%GROK_PORTABLE_ROOT%") do set "GROK_PORTABLE_ROOT=%%~fI"',
      'set "USERPROFILE=%GROK_PORTABLE_ROOT%\\data\\home"',
      'set "HOME=%GROK_PORTABLE_ROOT%\\data\\home"',
      'set "APPDATA=%GROK_PORTABLE_ROOT%\\data\\AppData\\Roaming"',
      'set "LOCALAPPDATA=%GROK_PORTABLE_ROOT%\\data\\AppData\\Local"',
      'set "GROK_BIN_DIR=%GROK_PORTABLE_ROOT%"',
      'set "GROK_HOME=%USERPROFILE%\\.grok"',
    ],
    optionalTail: const <String>[
      'for /d %%G in ("%GROK_PORTABLE_ROOT%\\runtime\\git\\*") do if exist "%%~fG\\cmd\\git.exe" set "PATH=%%~fG\\cmd;%PATH%"',
      'set "GROK_CHANNEL=stable"',
      'if not exist "%USERPROFILE%\\.grok" mkdir "%USERPROFILE%\\.grok" 2>nul',
      'if not exist "%APPDATA%" mkdir "%APPDATA%" 2>nul',
      'if not exist "%LOCALAPPDATA%" mkdir "%LOCALAPPDATA%" 2>nul',
    ],
  )) {
    return null;
  }
  String canonicalPackage = package;
  try {
    if (Directory(package).existsSync()) {
      canonicalPackage = Directory(package).resolveSymbolicLinksSync();
    }
  } catch (_) {
    return null;
  }
  final home = context.join(canonicalPackage, 'data', 'home', '.grok');
  if (!context.isAbsolute(home) ||
      home.startsWith(r'\\') ||
      home.startsWith('//')) {
    return null;
  }
  try {
    if (Directory(home).existsSync()) {
      return Directory(home).resolveSymbolicLinksSync();
    }
  } catch (_) {
    return null;
  }
  return home;
}

bool _matchesScriptLines(
  List<String> lines,
  List<String> required, {
  List<String> optionalTail = const <String>[],
}) {
  if (lines.length < required.length) return false;
  for (var index = 0; index < required.length; index += 1) {
    if (lines[index].toLowerCase() != required[index].toLowerCase()) {
      return false;
    }
  }
  var optionalCursor = 0;
  for (final line in lines.skip(required.length)) {
    while (optionalCursor < optionalTail.length &&
        optionalTail[optionalCursor].toLowerCase() != line.toLowerCase()) {
      optionalCursor += 1;
    }
    if (optionalCursor >= optionalTail.length) return false;
    optionalCursor += 1;
  }
  return true;
}

String? _redirectTarget(String line) {
  final match = RegExp(
    r'^@"([^"]+)"\s+%\*$',
    caseSensitive: false,
  ).firstMatch(line);
  if (match == null) return null;
  final target = match.group(1)!;
  final name = p.basename(target).toLowerCase();
  if (!const <String>{'grok.cmd', 'grok.bat'}.contains(name)) return null;
  return target;
}
