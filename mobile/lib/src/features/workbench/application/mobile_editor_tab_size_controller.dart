import 'package:alera_mobile/src/features/configuration_sync/infra/mobile_configuration_preferences.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_tab_size.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

export 'package:alera_mobile/src/features/workbench/domain/mobile_editor_tab_size.dart'
    show mobileEditorTabSizeKey;

part 'mobile_editor_tab_size_controller.g.dart';

abstract interface class MobileEditorTabSizeRepository {
  Future<int> load();
  Future<void> save(int value);
}

class LocalMobileEditorTabSizeRepository
    implements MobileEditorTabSizeRepository {
  @override
  Future<int> load() =>
      MobileConfigurationPreferences.transaction((prefs) async {
        final value = await prefs.getInt(mobileEditorTabSizeKey);
        return value == null
            ? defaultMobileEditorTabSize
            : normalizeMobileEditorTabSize(value);
      });

  @override
  Future<void> save(int value) => MobileConfigurationPreferences.transaction(
    (prefs) => prefs.setInt(
      mobileEditorTabSizeKey,
      normalizeMobileEditorTabSize(value),
    ),
  );
}

@Riverpod(keepAlive: true)
MobileEditorTabSizeRepository mobileEditorTabSizeRepository(Ref ref) =>
    LocalMobileEditorTabSizeRepository();

Duration? _noRetry(int count, Object error) => null;

@Riverpod(keepAlive: true, retry: _noRetry)
class MobileEditorTabSizeController extends _$MobileEditorTabSizeController {
  Future<void> _tail = Future.value();

  @override
  Future<int> build() async => normalizeMobileEditorTabSize(
    await ref.watch(mobileEditorTabSizeRepositoryProvider).load(),
  );

  Future<void> save(int value) {
    final next = normalizeMobileEditorTabSize(value);
    final operation = _tail.then((_) async {
      await future;
      if (!ref.mounted) throw StateError('Editor preferences are unavailable.');
      await ref.read(mobileEditorTabSizeRepositoryProvider).save(next);
      if (ref.mounted) state = AsyncData(next);
    });
    _tail = operation.then<void>((_) {}, onError: (Object _) {});
    return operation;
  }
}
