import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_autosave_prefs.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_tab_size.dart';
import 'package:flutter/foundation.dart';
import 'package:shared_preferences/shared_preferences.dart';

/// All participating repositories share this lane, including recovery after a crash.
class MobileConfigurationPreferences {
  static Future<void> _tail = Future<void>.value();
  static const journalKey = 'alera.configuration.applyJournal';
  static Future<T> transaction<T>(
    Future<T> Function(SharedPreferencesAsync) action, {
    SharedPreferencesAsync? preferences,
  }) {
    final result = Completer<T>();
    _tail = _tail.then((_) async {
      try {
        final prefs = preferences ?? SharedPreferencesAsync();
        await recover(prefs);
        result.complete(await action(prefs));
      } catch (error, stack) {
        result.completeError(error, stack);
      }
    });
    return result.future;
  }

  static Future<void> recover(SharedPreferencesAsync prefs) async {
    final raw = await prefs.getString(journalKey);
    if (raw == null) return;
    final writes = await compute(_decodeJournal, raw);
    for (final entry in writes.entries) {
      final value = entry.value;
      switch (value) {
        case String():
          await prefs.setString(entry.key, value);
        case int():
          await prefs.setInt(entry.key, value);
        case null:
          await prefs.remove(entry.key);
        default:
          throw const FormatException('Unsupported preference journal value.');
      }
    }
    await prefs.remove(journalKey);
  }

  static Future<void> apply(
    SharedPreferencesAsync prefs,
    Map<String, Object?> writes,
  ) async {
    await prefs.setString(journalKey, await compute(_encodeJournal, writes));
    await recover(prefs);
  }

  static Future<String?> dictation(SharedPreferencesAsync prefs) async {
    final existing = await prefs.getString('aiDictation.settings');
    if (existing != null) return existing;
    final legacy = await SharedPreferences.getInstance();
    final raw = legacy.getString('aiDictation.settings');
    if (raw != null) await prefs.setString('aiDictation.settings', raw);
    return raw;
  }
}

Map<String, Object?> _decodeJournal(String raw) {
  final writes = Map<String, Object?>.from(jsonDecode(raw) as Map);
  // Legacy journals contain only strings. The only new typed operations are
  // the editor's existing integer preference and removal of its two keys.
  for (final entry in writes.entries) {
    final value = entry.value;
    if (value is String) continue;
    if (entry.key == mobileEditorTabSizeKey &&
        (value == null ||
            value is int && normalizeMobileEditorTabSize(value) == value)) {
      continue;
    }
    if (entry.key == mobileEditorAutosaveKey && value == null) continue;
    throw const FormatException('Unsupported preference journal value.');
  }
  return writes;
}

String _encodeJournal(Map<String, Object?> writes) {
  final raw = jsonEncode(writes);
  _decodeJournal(raw);
  return raw;
}
