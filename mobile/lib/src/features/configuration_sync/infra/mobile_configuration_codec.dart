import 'dart:convert';

import 'package:alera_configuration/alera_configuration.dart';
import 'package:alera_mobile/src/features/ai_dictation/domain/mobile_ai_dictation_settings.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_accessory_layout.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_autosave_prefs.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_tab_size.dart';

import 'mobile_configuration_quick_keys.dart';

const mobileConfigurationDocumentKey = 'alera.configuration.mobile.document';
const mobileConfigurationAccessoryKey = 'alera.mobile.terminalAccessoryLayout';
const mobileConfigurationCodexKey = 'alera.mobile.codex.defaults';
const _editorSyncVersion = 1;
const _editorFields = ['tabSize', 'autosaveEnabled', 'autosaveDelaySeconds'];

JsonMap _editorPreferences(ConfigurationDocument document) => pickFields(
  jsonMap(jsonMap(jsonMap(document.json['desktop'])['settings'])['editor']),
  _editorFields,
);

JsonMap _desktopWithEditorPreferences(JsonMap desktop, JsonMap preferences) {
  final settings = jsonMap(desktop['settings']);
  final editor = jsonMap(settings['editor']);
  if (preferences.isEmpty && !editor.keys.any(_editorFields.contains)) {
    return desktop;
  }
  editor.removeWhere((key, _) => _editorFields.contains(key));
  editor.addAll(preferences);
  if (editor.isEmpty) {
    settings.remove('editor');
  } else {
    settings['editor'] = editor;
  }
  if (settings.isEmpty) {
    desktop.remove('settings');
  } else {
    desktop['settings'] = settings;
  }
  return desktop;
}

JsonMap _readEditorPreferences(Map<String, String?> raw) {
  final tabSize = int.tryParse(raw['editorTabSize'] ?? '');
  JsonMap autosave;
  try {
    autosave = _decode(raw['editorAutosave']);
  } on FormatException {
    autosave = {};
  }
  // An unset phone value is not an explicit preference. In particular the
  // first synchronization must not upload defaults over the desktop.
  final normalized = MobileEditorAutosavePrefs.fromJson(autosave);
  return {
    if (tabSize != null) 'tabSize': normalizeMobileEditorTabSize(tabSize),
    if (autosave['enabled'] is bool) 'autosaveEnabled': normalized.enabled,
    if (autosave['delaySeconds'] is int)
      'autosaveDelaySeconds': normalized.delaySeconds,
  };
}

ConfigurationRevision? _reviewBase(JsonMap state) {
  if (state['base'] == null) return null;
  final base = ConfigurationRevision.fromJson(jsonMap(state['base']));
  if (state['editorSyncVersion'] == _editorSyncVersion) return base;
  // Earlier phones retained desktop blocks but never owned these leaves.
  // Treat their first editor sync as a fresh three-way merge, not a deletion
  // of every previously observed but locally unset desktop preference.
  return ConfigurationRevision(
    revision: base.revision,
    document: base.document.withBlocks({
      'desktop': _desktopWithEditorPreferences(
        jsonMap(base.document.json['desktop']),
        {},
      ),
    }),
    deviceName: base.deviceName,
    createdAt: base.createdAt,
    summary: base.summary,
  );
}

ConfigurationLocalSnapshot decodeMobileConfigurationSnapshot(
  Map<String, String?> raw,
) {
  final state = _decode(raw['state']);
  final stored = _decode(raw['document']);
  final document = stored.isEmpty
      ? ConfigurationDocument.empty()
      : ConfigurationDocument(stored);
  final dictation = MobileAiDictationSettings.fromJson(
    _decode(raw['dictation']),
  );
  final accessory = _decode(raw['accessory']);
  final codex = _decode(raw['codex']);
  final retained = jsonMap(document.json['mobile']);
  final mobile = {
    ...retained,
    'quickKeys': preserveQuickKeys(
      jsonMap(retained['quickKeys']),
      accessory.isEmpty
          ? TerminalAccessoryLayout.defaults().toJson()
          : accessory,
    ),
    'codex': {...jsonMap(retained['codex']), ...jsonMap(codex)},
    'dictation': {
      ...jsonMap(retained['dictation']),
      ...pickFields(dictation.toJson(), mobileDictationFields),
    },
  };
  final next = document.withBlocks({
    'mobile': mobile,
    'desktop': _desktopWithEditorPreferences(
      jsonMap(document.json['desktop']),
      _readEditorPreferences(raw),
    ),
  });
  return ConfigurationLocalSnapshot(
    document: next,
    fingerprint: configurationDigest({'document': next.json, 'state': state}),
    base: _reviewBase(state),
    pending: state['pending'] == null ? null : jsonMap(state['pending']),
  );
}

typedef MobileConfigurationApplication = ({
  ConfigurationDocument document,
  ConfigurationDocument before,
  ConfigurationRevision? base,
  JsonMap? pending,
  String stateKey,
  String backupKey,
  String? dictationRaw,
  List<String> hostPreferenceKeys,
});

Map<String, Object?> encodeMobileConfigurationApplication(
  MobileConfigurationApplication input,
) {
  final mobile = jsonMap(input.document.json['mobile']);
  final beforeMobile = jsonMap(input.before.json['mobile']);
  // Preference-only sync must not fan out unchanged global Codex defaults
  // into independent per-Host overrides.
  final codexChanged = !sameJson(mobile['codex'], beforeMobile['codex']);
  final oldDictation = _decode(input.dictationRaw);
  final dictation = MobileAiDictationSettings.fromJson({
    ...(oldDictation
      ..removeWhere((key, _) => mobileDictationFields.contains(key))),
    ...pickFields(jsonMap(mobile['dictation']), mobileDictationFields),
  });
  final keys = TerminalAccessoryLayout.fromJson(jsonMap(mobile['quickKeys']));
  final editor = _editorPreferences(input.document);
  final editorChanged = !sameJson(editor, _editorPreferences(input.before));
  final size = editor['tabSize'];
  final enabled = editor['autosaveEnabled'];
  final delay = editor['autosaveDelaySeconds'];
  if ((editor.containsKey('tabSize') &&
          (size is! int || normalizeMobileEditorTabSize(size) != size)) ||
      (editor.containsKey('autosaveEnabled') && enabled is! bool) ||
      (editor.containsKey('autosaveDelaySeconds') &&
          (delay is! int ||
              delay < MobileEditorAutosavePrefs.minDelaySeconds ||
              delay > MobileEditorAutosavePrefs.maxDelaySeconds))) {
    throw const FormatException(
      'Unsupported editor preference. Choose a supported value before importing.',
    );
  }
  final autosave = {
    if (editor.containsKey('autosaveEnabled')) 'enabled': enabled,
    if (editor.containsKey('autosaveDelaySeconds')) 'delaySeconds': delay,
  };
  _requireSupportedValues(
    pickFields(jsonMap(mobile['dictation']), mobileDictationFields),
    dictation.toJson(),
  );
  final keyVersion = jsonMap(mobile['quickKeys'])['version'];
  if (keyVersion != null && keyVersion != terminalAccessoryLayoutVersion) {
    throw const FormatException(
      'Update Alera to import this quick key format.',
    );
  }
  return {
    mobileConfigurationDocumentKey: jsonEncode(input.document.json),
    input.stateKey: jsonEncode({
      'base': input.base?.toJson(),
      'pending': input.pending,
      'editorSyncVersion': _editorSyncVersion,
    }),
    input.backupKey: jsonEncode(input.before.json),
    mobileConfigurationAccessoryKey: jsonEncode({
      ...keys.toJson(),
      ...jsonMap(mobile['quickKeys']),
    }),
    mobileConfigurationCodexKey: jsonEncode(jsonMap(mobile['codex'])),
    'aiDictation.settings': jsonEncode(dictation.toJson()),
    if (editorChanged) mobileEditorTabSizeKey: size,
    if (editorChanged)
      mobileEditorAutosaveKey: autosave.isEmpty ? null : jsonEncode(autosave),
    if (codexChanged)
      for (final key in input.hostPreferenceKeys)
        key: jsonEncode(jsonMap(mobile['codex'])),
  };
}

String encodeMobileConfigurationPublication(
  ({String? state, String operationId, ConfigurationRevision revision}) input,
) {
  final state = _decode(input.state);
  if (jsonMap(state['pending'])['operationId'] != input.operationId) {
    throw StateError('Pending upload changed. Review again.');
  }
  return jsonEncode({
    'base': input.revision.toJson(),
    'pending': null,
    if (state['editorSyncVersion'] == _editorSyncVersion)
      'editorSyncVersion': _editorSyncVersion,
  });
}

JsonMap _decode(String? raw) => raw == null ? {} : jsonMap(jsonDecode(raw));

void _requireSupportedValues(JsonMap imported, JsonMap parsed) {
  for (final entry in imported.entries) {
    if (!sameJson(entry.value, parsed[entry.key])) {
      throw FormatException(
        'Unsupported phone setting: ${entry.key}. Update Alera before importing.',
      );
    }
  }
}
