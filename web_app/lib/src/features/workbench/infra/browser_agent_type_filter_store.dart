import 'dart:convert';

import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:web/web.dart' as web;

/// Persists the shared Agent type filter selection in browser localStorage.
class BrowserAgentTypeFilterStore implements AgentTypeFilterStore {
  static const String storageKey = 'alera.agentTypeFilter';

  @override
  Future<Set<String>> load() async {
    try {
      final raw = web.window.localStorage.getItem(storageKey);
      if (raw == null || raw.isEmpty) return const <String>{};
      final decoded = jsonDecode(raw);
      return decoded is List
          ? decoded.whereType<String>().toSet()
          : const <String>{};
    } on Object {
      return const <String>{};
    }
  }

  @override
  Future<void> save(Set<String> keys) async {
    try {
      final sorted = keys.toList()..sort();
      web.window.localStorage.setItem(storageKey, jsonEncode(sorted));
    } on Object {
      // Blocked storage must not break filtering.
    }
  }
}

AgentTypeFilterStore createAgentTypeFilterStore() =>
    BrowserAgentTypeFilterStore();
