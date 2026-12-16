import 'package:alera_mobile/src/features/settings/presentation/mobile_editor_autosave_tile.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_editor_autosave_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_editor_autosave_scheduler.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_autosave_prefs.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:shared_preferences_platform_interface/in_memory_shared_preferences_async.dart';
import 'package:shared_preferences_platform_interface/shared_preferences_async_platform_interface.dart';

class _Prefs implements MobileEditorAutosaveRepository {
  MobileEditorAutosavePrefs prefs = MobileEditorAutosavePrefs.defaults;
  @override
  Future<MobileEditorAutosavePrefs> load() async => prefs;
  @override
  Future<void> save(MobileEditorAutosavePrefs prefs) async =>
      this.prefs = prefs;
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() {
    SharedPreferencesAsyncPlatform.instance =
        InMemorySharedPreferencesAsync.empty();
  });

  test('autosave defaults off, persists atomically and bounds delay', () async {
    final repository = LocalMobileEditorAutosaveRepository();
    expect((await repository.load()).enabled, isFalse);
    await repository.save(
      const MobileEditorAutosavePrefs(enabled: true, delaySeconds: 60),
    );
    expect((await LocalMobileEditorAutosaveRepository().load()).toJson(), {
      'enabled': true,
      'delaySeconds': 60,
    });
    await repository.save(
      const MobileEditorAutosavePrefs(enabled: false, delaySeconds: 0),
    );
    expect((await repository.load()).toJson(), {
      'enabled': false,
      'delaySeconds': 1,
    });
    await SharedPreferencesAsync().setString(
      mobileEditorAutosaveKey,
      '{invalid',
    );
    expect((await repository.load()).enabled, isFalse);
  });

  testWidgets('autosave scheduler coalesces edits and cancels on disposal', (
    tester,
  ) async {
    final scheduler = MobileEditorAutosaveScheduler();
    var calls = 0;
    void fire() => calls++;
    scheduler.schedule(const Duration(seconds: 2), fire);
    await tester.pump(const Duration(seconds: 1));
    scheduler.schedule(const Duration(seconds: 2), fire);
    await tester.pump(const Duration(seconds: 1));
    expect(calls, 0);
    await tester.pump(const Duration(seconds: 1));
    expect(calls, 1);
    scheduler.schedule(const Duration(seconds: 1), fire);
    scheduler.cancel();
    await tester.pump(const Duration(seconds: 1));
    expect(calls, 1);
    scheduler.schedule(const Duration(seconds: 1), fire);
    scheduler.dispose();
    await tester.pump(const Duration(seconds: 2));
    expect(calls, 1);
  });

  testWidgets(
    'settings explicitly enable autosave and remember delay after remount',
    (tester) async {
      final repository = _Prefs();
      Future<void> mount() async {
        await tester.pumpWidget(
          ProviderScope(
            overrides: [
              mobileEditorAutosaveRepositoryProvider.overrideWithValue(
                repository,
              ),
            ],
            child: const MaterialApp(
              home: Scaffold(body: MobileEditorAutosaveTile()),
            ),
          ),
        );
        await tester.pumpAndSettle();
      }

      await mount();
      expect(
        tester.widget<SwitchListTile>(find.byType(SwitchListTile)).value,
        isFalse,
      );
      await tester.tap(find.byType(SwitchListTile));
      await tester.pumpAndSettle();
      expect(repository.prefs.enabled, isTrue);
      await tester.tap(find.text('1 s'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('2 s'));
      await tester.pumpAndSettle();
      expect(repository.prefs.delaySeconds, 2);
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      await mount();
      expect(find.text('2 s'), findsOneWidget);
      expect(
        tester.widget<SwitchListTile>(find.byType(SwitchListTile)).value,
        isTrue,
      );
    },
  );
}
