import 'dart:io' show Platform;

/// Prepare independent launch resources concurrently, but merge their values
/// in the same order as the former sequential initialization.
///
/// These resources are optional: a failed preparation must not prevent an
/// ordinary shell from opening. A loader can return partially prepared values
/// when a later step of its own preparation fails.
Future<Map<String, String>?> prepareTerminalLaunchEnvironment({
  required Map<String, String> base,
  required Future<Map<String, String>> Function() prepareShim,
  Future<Map<String, String>> Function()? prepareClaudeHooks,
}) async {
  Future<Map<String, String>> optional(
    Future<Map<String, String>> Function() prepare,
  ) async {
    try {
      return await prepare();
    } catch (_) {
      return <String, String>{};
    }
  }

  final environment = <String, String>{...base};
  final prepared = await Future.wait(<Future<Map<String, String>>>[
    optional(prepareShim),
    if (prepareClaudeHooks != null) optional(prepareClaudeHooks),
  ]);
  for (final values in prepared) {
    mergeTerminalLaunchEnvironment(environment, values);
  }
  return environment.isEmpty ? null : environment;
}

/// Merges terminal-launch environment values while treating wrapper paths as a
/// platform path list rather than filesystem path segments.
void mergeTerminalLaunchEnvironment(
  Map<String, String> target,
  Map<String, String>? source,
) {
  if (source == null || source.isEmpty) {
    return;
  }
  final wrapperEntries = <String>[
    ..._splitPathList(target['ALERA_AGENT_WRAPPER_PATH']),
    ..._splitPathList(source['ALERA_AGENT_WRAPPER_PATH']),
  ];
  target.addAll(source);
  if (wrapperEntries.isEmpty) {
    target.remove('ALERA_AGENT_WRAPPER_PATH');
    return;
  }
  final seen = <String>{};
  target['ALERA_AGENT_WRAPPER_PATH'] = wrapperEntries
      .where((entry) => entry.isNotEmpty && seen.add(entry))
      .join(_pathListSeparator);
}

List<String> _splitPathList(String? value) {
  if (value == null || value.isEmpty) {
    return const <String>[];
  }
  return value
      .split(_pathListSeparator)
      .where((entry) => entry.isNotEmpty)
      .toList(growable: false);
}

String get _pathListSeparator => Platform.isWindows ? ';' : ':';
