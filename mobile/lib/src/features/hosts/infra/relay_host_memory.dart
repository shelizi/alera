import 'dart:convert';

import 'package:logging/logging.dart';
import 'package:shared_preferences/shared_preferences.dart';

/// Which Hosts each account showed over the relay. An account server that no
/// longer lets this phone in names none, so what was lost while the app was
/// closed could not be told apart without it. Only IDs are kept.
class RelayHostMemory {
  static const _prefix = 'alera.mobile.relayHosts.';

  Future<Set<String>> of(String accountId) async {
    try {
      final kept = await SharedPreferencesAsync().getString(
        '$_prefix$accountId',
      );
      if (kept == null) return {};
      return {
        for (final id in jsonDecode(kept) as List<dynamic>)
          if (id is String) id,
      };
    } on Object catch (error, stackTrace) {
      _warn(error, stackTrace);
      return {};
    }
  }

  Future<void> keep(String accountId, Set<String> runtimeIds) async {
    try {
      await SharedPreferencesAsync().setString(
        '$_prefix$accountId',
        jsonEncode(runtimeIds.toList()..sort()),
      );
    } on Object catch (error, stackTrace) {
      _warn(error, stackTrace);
    }
  }

  void _warn(Object error, StackTrace stackTrace) =>
      Logger('RelayHostMemory')
          .warning('could not keep the relay hosts', error, stackTrace);
}
