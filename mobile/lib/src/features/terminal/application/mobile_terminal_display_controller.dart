import 'dart:convert';

import 'package:alera_mobile/src/features/terminal/domain/mobile_terminal_display_prefs.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:shared_preferences/shared_preferences.dart';

const mobileTerminalDisplayPrefsKey = 'alera.mobile.terminalDisplay';

abstract interface class MobileTerminalDisplayRepository {
  Future<MobileTerminalDisplayPrefs> load();
  Future<void> save(MobileTerminalDisplayPrefs prefs);
}

class LocalMobileTerminalDisplayRepository
    implements MobileTerminalDisplayRepository {
  @override
  Future<MobileTerminalDisplayPrefs> load() async {
    final storage = await SharedPreferences.getInstance();
    final raw = storage.get(mobileTerminalDisplayPrefsKey);
    if (raw is! String) return MobileTerminalDisplayPrefs.defaults;
    try {
      final decoded = jsonDecode(raw);
      if (decoded is Map<String, dynamic>) {
        return MobileTerminalDisplayPrefs.fromJson(decoded);
      }
    } on FormatException {
      // Old/corrupt local data never prevents attaching a terminal.
    }
    return MobileTerminalDisplayPrefs.defaults;
  }

  @override
  Future<void> save(MobileTerminalDisplayPrefs prefs) async {
    final storage = await SharedPreferences.getInstance();
    if (!await storage.setString(
      mobileTerminalDisplayPrefsKey,
      jsonEncode(prefs.toJson()),
    )) {
      throw StateError('Could not save terminal display settings.');
    }
  }
}

final mobileTerminalDisplayRepositoryProvider =
    Provider<MobileTerminalDisplayRepository>(
      (ref) => LocalMobileTerminalDisplayRepository(),
    );

final mobileTerminalDisplayControllerProvider =
    AsyncNotifierProvider<
      MobileTerminalDisplayController,
      MobileTerminalDisplayPrefs
    >(
      MobileTerminalDisplayController.new,
      // Missing storage should not produce retry timers in a live terminal.
      retry: (count, error) => null,
    );

class MobileTerminalDisplayController
    extends AsyncNotifier<MobileTerminalDisplayPrefs> {
  Future<void> _tail = Future.value();

  @override
  Future<MobileTerminalDisplayPrefs> build() =>
      ref.watch(mobileTerminalDisplayRepositoryProvider).load();

  Future<void> save(MobileTerminalDisplayPrefs prefs) {
    final next = MobileTerminalDisplayPrefs.fromJson(prefs.toJson());
    final operation = _tail.then((_) async {
      await future;
      if (!ref.mounted) {
        throw StateError('Display settings no longer available.');
      }
      await ref.read(mobileTerminalDisplayRepositoryProvider).save(next);
      if (ref.mounted) state = AsyncData(next);
    });
    _tail = operation.then<void>((_) {}, onError: (Object _) {});
    return operation;
  }
}
