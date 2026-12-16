import 'package:alera_mobile/src/features/configuration_sync/infra/mobile_configuration_preferences.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_theme.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'mobile_editor_theme_controller.g.dart';

const mobileEditorThemeKey = 'alera.mobile.editor.theme';

abstract interface class MobileEditorThemeRepository {
  Future<String> load();
  Future<void> save(String name);
}

class LocalMobileEditorThemeRepository implements MobileEditorThemeRepository {
  @override
  Future<String> load() => MobileConfigurationPreferences.transaction(
    (prefs) async =>
        normalizeMobileEditorTheme(await prefs.getString(mobileEditorThemeKey)),
  );

  @override
  Future<void> save(String name) => MobileConfigurationPreferences.transaction(
    (prefs) =>
        prefs.setString(mobileEditorThemeKey, normalizeMobileEditorTheme(name)),
  );
}

@Riverpod(keepAlive: true)
MobileEditorThemeRepository mobileEditorThemeRepository(Ref ref) =>
    LocalMobileEditorThemeRepository();

Duration? _noRetry(int count, Object error) => null;

@Riverpod(keepAlive: true, retry: _noRetry)
class MobileEditorThemeController extends _$MobileEditorThemeController {
  Future<void> _tail = Future.value();

  @override
  Future<String> build() async => normalizeMobileEditorTheme(
    await ref.watch(mobileEditorThemeRepositoryProvider).load(),
  );

  Future<void> save(String name) {
    final next = normalizeMobileEditorTheme(name);
    final operation = _tail.then((_) async {
      await future;
      if (!ref.mounted) throw StateError('Editor preferences are unavailable.');
      await ref.read(mobileEditorThemeRepositoryProvider).save(next);
      if (ref.mounted) state = AsyncData(next);
    });
    _tail = operation.then<void>((_) {}, onError: (Object _) {});
    return operation;
  }
}
