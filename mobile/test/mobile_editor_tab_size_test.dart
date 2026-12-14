import 'package:alera_mobile/src/features/settings/presentation/mobile_editor_settings_tile.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_editor_tab_size_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:shared_preferences_platform_interface/in_memory_shared_preferences_async.dart';
import 'package:shared_preferences_platform_interface/shared_preferences_async_platform_interface.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() {
    SharedPreferencesAsyncPlatform.instance =
        InMemorySharedPreferencesAsync.empty();
  });

  test('tab size persists and invalid stored values are bounded', () async {
    expect(await LocalMobileEditorTabSizeRepository().load(), 4);
    await LocalMobileEditorTabSizeRepository().save(2);
    expect(await LocalMobileEditorTabSizeRepository().load(), 2);
    await SharedPreferencesAsync().setInt(mobileEditorTabSizeKey, 50);
    expect(await LocalMobileEditorTabSizeRepository().load(), 8);
    await LocalMobileEditorTabSizeRepository().save(-3);
    expect(await LocalMobileEditorTabSizeRepository().load(), 1);
  });

  testWidgets(
    'editor settings saves a selected value and restores it after remount',
    (tester) async {
      final repository = _MemoryTabSizeRepository();
      Future<void> mount() async {
        await tester.pumpWidget(
          ProviderScope(
            overrides: [
              mobileEditorTabSizeRepositoryProvider.overrideWithValue(
                repository,
              ),
            ],
            child: MaterialApp(
              home: Scaffold(body: const MobileEditorSettingsTile()),
            ),
          ),
        );
        await tester.pumpAndSettle();
      }

      await mount();
      expect(find.text('4 spaces'), findsOneWidget);
      await tester.tap(find.text('4 spaces'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('2 spaces'));
      await tester.pumpAndSettle();
      expect(find.text('2 spaces'), findsOneWidget);
      expect(repository.value, 2);
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      await mount();
      expect(find.text('2 spaces'), findsOneWidget);
    },
  );
}

class _MemoryTabSizeRepository implements MobileEditorTabSizeRepository {
  int value = 4;

  @override
  Future<int> load() async => value;

  @override
  Future<void> save(int value) async => this.value = value;
}
