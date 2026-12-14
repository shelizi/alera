import 'configuration_document.dart';

// Initial private sync is deliberately limited to typed, non-secret
// preferences. Unknown and free-form settings stay on the local device.
const _rules = <String, String>{
  'desktop/settings/general/confirmProjectRemoval': 'bool',
  'desktop/settings/general/confirmWorkspaceRemoval': 'bool',
  'desktop/settings/general/showTrayIcon': 'bool',
  'desktop/settings/general/showDockBadge': 'bool',
  'desktop/settings/general/showTrayBadge': 'bool',
  'desktop/settings/general/autoArchiveWorkspacesAfterDays': 'int:0:10000',
  'desktop/settings/terminal/fontSize': 'number:8:48',
  'desktop/settings/terminal/lineHeight': 'number:0.8:2.4',
  'desktop/settings/terminal/paddingX': 'number:0:200',
  'desktop/settings/terminal/paddingY': 'number:0:200',
  'desktop/settings/terminal/cursorOpacity': 'number:0:1',
  'desktop/settings/terminal/backgroundOpacity': 'number:0:1',
  'desktop/settings/terminal/fontWeight': 'int:100:900',
  'desktop/settings/terminal/tuiScrollSensitivity': 'int:1:10',
  'desktop/settings/terminal/cursorBlink': 'bool',
  'desktop/settings/terminal/showComposerByDefault': 'bool',
  'desktop/settings/terminal/cursorShape': 'block|bar|underline',
  'desktop/settings/terminal/toolbarCorner':
      'topLeft|topRight|bottomLeft|bottomRight',
  'desktop/settings/editor/tabSize': 'int:1:16',
  'desktop/settings/editor/autosaveDelaySeconds': 'int:1:60',
  'desktop/settings/editor/autosaveEnabled': 'bool',
  'desktop/settings/agents/agentStatusNotificationsEnabled': 'bool',
  'desktop/settings/agents/agentStatusFinishedNotificationsEnabled': 'bool',
  'desktop/settings/agents/showTabTitlesInSidebar': 'bool',
  'desktop/settings/agents/showTaskSummariesInSidebar': 'bool',
  'mobile/dictation/rewriteMode': 'off|cleanUp|summarize',
  'mobile/dictation/language':
      'null|zh|en|ja|ko|zh-TW|zh-CN|en-US|en-GB|ja-JP|ko-KR',
};

/// Editor fields implemented on both phone and desktop. Their canonical
/// wire paths remain unchanged; the phone must not own other desktop leaves.
const sharedEditorPreferencePaths = <String>{
  'desktop/settings/editor/tabSize',
  'desktop/settings/editor/autosaveEnabled',
  'desktop/settings/editor/autosaveDelaySeconds',
};

void requirePrivatePreferencePaths(Set<String> paths) {
  if (!paths.every(_rules.containsKey)) {
    throw ArgumentError('Preference ownership must use allowlisted leaves.');
  }
}

bool _valid(Object? value, String rule) {
  if (rule == 'bool') return value is bool;
  final parts = rule.split(':');
  if (parts.length == 3) {
    if (value is! num || !value.isFinite) return false;
    if (parts[0] == 'int' && value is! int) return false;
    return value >= num.parse(parts[1]) && value <= num.parse(parts[2]);
  }
  return value == null
      ? rule.split('|').contains('null')
      : value is String && rule.split('|').contains(value) && value != 'null';
}

(bool, Object?) _read(JsonMap root, List<String> path) {
  Object? current = root;
  for (final key in path) {
    if (current is! Map || !current.containsKey(key)) return (false, null);
    current = current[key];
  }
  return (true, current);
}

void _write(
  JsonMap root,
  List<String> path,
  Object? value, {
  bool remove = false,
}) {
  var parent = root;
  for (final key in path.take(path.length - 1)) {
    if (remove && parent[key] is! Map) return;
    final child = jsonMap(parent[key]);
    parent[key] = child;
    parent = child;
  }
  if (remove) {
    parent.remove(path.last);
  } else {
    parent[path.last] = value;
  }
}

/// This projection is the ONLY document that may cross the private cloud
/// boundary. Catalogs, commands, prompts, credentials and provider URLs
/// never enter the cloud merge.
ConfigurationDocument privatePreferences(ConfigurationDocument full) {
  final output = ConfigurationDocument.empty().json;
  for (final entry in _rules.entries) {
    final path = entry.key.split('/');
    final (present, value) = _read(full.json, path);
    if (present && _valid(value, entry.value)) _write(output, path, value);
  }
  return ConfigurationDocument(output);
}

void requirePrivatePreferences(ConfigurationDocument document) {
  if (!sameJson(document.json, privatePreferences(document).json)) {
    throw StateError(
      'This configuration contains fields outside private preference sync. Review or reset the older cloud snapshot separately.',
    );
  }
}

/// Apply only owned, validated preference leaves. Everything else remains
/// unchanged, including local-only catalogs and unknown future fields.
ConfigurationDocument applyPrivatePreferences(
  ConfigurationDocument local,
  ConfigurationDocument portable,
  Set<String> ownedBlocks, {
  Set<String> additionalPaths = const {},
}) {
  requirePrivatePreferences(portable);
  requirePrivatePreferencePaths(additionalPaths);
  final result = ConfigurationDocument(local.json).json;
  for (final entry in _rules.entries) {
    final path = entry.key.split('/');
    if (!ownedBlocks.contains(path.first) &&
        !additionalPaths.contains(entry.key)) {
      continue;
    }
    final (present, value) = _read(portable.json, path);
    if (present) {
      _write(result, path, value);
    } else {
      final (localPresent, localValue) = _read(local.json, path);
      if (localPresent && _valid(localValue, entry.value)) {
        _write(result, path, null, remove: true);
      }
    }
  }
  return ConfigurationDocument(result);
}
