import 'dart:convert';

import 'package:alera_mobile/src/features/configuration_sync/infra/mobile_configuration_preferences.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_autosave_prefs.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

export 'package:alera_mobile/src/features/workbench/domain/mobile_editor_autosave_prefs.dart'
    show mobileEditorAutosaveKey;

part 'mobile_editor_autosave_controller.g.dart';

abstract interface class MobileEditorAutosaveRepository {
  Future<MobileEditorAutosavePrefs> load();
  Future<void> save(MobileEditorAutosavePrefs prefs);
}

class LocalMobileEditorAutosaveRepository
    implements MobileEditorAutosaveRepository {
  @override
  Future<MobileEditorAutosavePrefs> load() =>
      MobileConfigurationPreferences.transaction((prefs) async {
        final raw = await prefs.getString(mobileEditorAutosaveKey);
        if (raw == null) return MobileEditorAutosavePrefs.defaults;
        try {
          final decoded = jsonDecode(raw);
          if (decoded is Map<String, dynamic>) {
            return MobileEditorAutosavePrefs.fromJson(decoded);
          }
        } on FormatException {
          // Corrupt preferences must never silently enable remote writes.
        }
        return MobileEditorAutosavePrefs.defaults;
      });

  @override
  Future<void> save(MobileEditorAutosavePrefs prefs) =>
      MobileConfigurationPreferences.transaction(
        (storage) => storage.setString(
          mobileEditorAutosaveKey,
          jsonEncode(
            MobileEditorAutosavePrefs.fromJson(prefs.toJson()).toJson(),
          ),
        ),
      );
}

@Riverpod(keepAlive: true)
MobileEditorAutosaveRepository mobileEditorAutosaveRepository(Ref ref) =>
    LocalMobileEditorAutosaveRepository();

Duration? _noRetry(int count, Object error) => null;

@Riverpod(keepAlive: true, retry: _noRetry)
class MobileEditorAutosaveController extends _$MobileEditorAutosaveController {
  Future<void> _tail = Future.value();

  @override
  Future<MobileEditorAutosavePrefs> build() =>
      ref.watch(mobileEditorAutosaveRepositoryProvider).load();

  Future<void> save(MobileEditorAutosavePrefs prefs) {
    final next = MobileEditorAutosavePrefs.fromJson(prefs.toJson());
    final operation = _tail.then((_) async {
      await future;
      if (!ref.mounted) throw StateError('Editor preferences are unavailable.');
      await ref.read(mobileEditorAutosaveRepositoryProvider).save(next);
      if (ref.mounted) state = AsyncData(next);
    });
    _tail = operation.then<void>((_) {}, onError: (Object _) {});
    return operation;
  }
}
