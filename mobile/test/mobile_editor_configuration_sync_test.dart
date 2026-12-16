import 'dart:convert';

import 'package:alera_configuration/alera_configuration.dart';
import 'package:alera_mobile/src/features/configuration_sync/infra/mobile_configuration_preferences.dart';
import 'package:alera_mobile/src/features/configuration_sync/infra/mobile_configuration_target.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_editor_autosave_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_editor_tab_size_controller.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_autosave_prefs.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:shared_preferences_platform_interface/in_memory_shared_preferences_async.dart';
import 'package:shared_preferences_platform_interface/shared_preferences_async_platform_interface.dart';

class _EditorCloud implements ConfigurationCloud {
  _EditorCloud(this.current);
  ConfigurationRevision? current;
  int writes = 0;
  @override
  Future<ConfigurationRevision?> head() async => current;
  @override
  Future<List<JsonMap>> history() async => [];
  @override
  Future<ConfigurationRevision> revision(int revision) async => current!;
  @override
  Future<ConfigurationRevision> publish(JsonMap operation) async {
    expect(operation['expectedRevision'], current?.revision);
    writes++;
    return current = ConfigurationRevision(
      revision: (current?.revision ?? 0) + 1,
      document: ConfigurationDocument(jsonMap(operation['document'])),
    );
  }
}

JsonMap _editor(ConfigurationDocument document) =>
    jsonMap(jsonMap(jsonMap(document.json['desktop'])['settings'])['editor']);

MobileConfigurationTarget _target() => MobileConfigurationTarget(
  accountId: 'one',
  onApplied: () {},
  ensureAccount: () async {},
);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() {
    SharedPreferencesAsyncPlatform.instance =
        InMemorySharedPreferencesAsync.empty();
    SharedPreferences.setMockInitialValues({});
  });

  test('older phones import shared editor preferences without deleting desktop values', () async {
    final prefs = SharedPreferencesAsync();
    final desktop = ConfigurationDocument.empty().withBlocks({
      'desktop': {
        'settings': {
          'editor': {
            'tabSize': 2,
            'autosaveEnabled': true,
            'autosaveDelaySeconds': 7,
          },
          'terminal': {'fontSize': 20},
        },
      },
    });
    final revision = ConfigurationRevision(revision: 5, document: desktop);
    // Before editor parity an existing phone could retain a full remote
    // revision without owning any of its editor preferences.
    await prefs.setString(
      'alera.configuration.mobile.document',
      jsonEncode(desktop.json),
    );
    await prefs.setString(
      'alera.configuration.state.one',
      jsonEncode({'base': revision.toJson(), 'pending': null}),
    );
    await prefs.setString('alera.mobile.editor.theme', 'Nord');
    final phone = _target();
    final cloud = _EditorCloud(revision);
    final sync = ConfigurationSyncService(
      cloud: cloud,
      target: phone,
      preferencesOnly: true,
      privateOrigin: 'https://private.example.test',
      additionalPrivatePreferencePaths: sharedEditorPreferencePaths,
    );
    final before = await phone.read();
    expect(_editor(before.document), isEmpty);
    expect(_editor(before.base!.document), isEmpty);
    final review = await sync.review();
    expect(review.merge.hasUnresolved, isFalse);
    await sync.apply(review, upload: false);
    expect(cloud.writes, 0);
    expect(await LocalMobileEditorTabSizeRepository().load(), 2);
    expect((await LocalMobileEditorAutosaveRepository().load()).toJson(), {
      'enabled': true,
      'delaySeconds': 7,
    });
    expect(await prefs.getString('alera.mobile.editor.theme'), 'Nord');
    expect(_editor((await phone.read()).base!.document), _editor(desktop));
    expect(
      await prefs.getString(MobileConfigurationPreferences.journalKey),
      isNull,
    );

    await LocalMobileEditorTabSizeRepository().save(6);
    await LocalMobileEditorAutosaveRepository().save(
      const MobileEditorAutosavePrefs(enabled: false, delaySeconds: 12),
    );
    final upload = await sync.review();
    expect(upload.merge.hasUnresolved, isFalse);
    await sync.apply(upload, upload: true);
    expect(_editor(cloud.current!.document), {
      'tabSize': 6,
      'autosaveEnabled': false,
      'autosaveDelaySeconds': 12,
    });
    expect(
      jsonMap(
        jsonMap(cloud.current!.document.json['desktop'])['settings'],
      )['terminal'],
      {'fontSize': 20},
    );
    expect(cloud.current!.revision, 6);
    expect((await phone.read()).base!.revision, 6);
  });

  test(
    'editor changes invalidate a stale review before any sync write',
    () async {
      final phone = _target();
      final before = await phone.read();
      await LocalMobileEditorTabSizeRepository().save(3);
      await expectLater(
        phone.apply(
          document: before.document,
          expectedFingerprint: before.fingerprint,
          base: null,
          pending: null,
        ),
        throwsStateError,
      );
      expect(await LocalMobileEditorTabSizeRepository().load(), 3);
    },
  );

  test('unsupported imported editor value is rejected before journal or settings change', () async {
    final prefs = SharedPreferencesAsync();
    final phone = _target();
    final before = await phone.read();
    await expectLater(
      phone.apply(
        document: before.document.withBlocks({
          'desktop': {
            'settings': {
              'editor': {'tabSize': 16, 'autosaveEnabled': true},
            },
          },
        }),
        expectedFingerprint: before.fingerprint,
        base: null,
        pending: null,
      ),
      throwsFormatException,
    );
    expect(
      await prefs.getString(MobileConfigurationPreferences.journalKey),
      isNull,
    );
    expect((await phone.read()).fingerprint, before.fingerprint);
    expect(
      (await LocalMobileEditorAutosaveRepository().load()).enabled,
      isFalse,
    );
  });

  test('explicit editor reset removes preferences and typed journal recovers after interruption', () async {
    final prefs = SharedPreferencesAsync();
    await prefs.setString(
      MobileConfigurationPreferences.journalKey,
      jsonEncode({
        mobileEditorTabSizeKey: 7,
        mobileEditorAutosaveKey: jsonEncode({
          'enabled': true,
          'delaySeconds': 20,
        }),
      }),
    );
    expect(await LocalMobileEditorTabSizeRepository().load(), 7);
    expect(
      (await LocalMobileEditorAutosaveRepository().load()).delaySeconds,
      20,
    );
    final phone = _target();
    final before = await phone.read();
    final reset = applyPrivatePreferences(
      before.document,
      ConfigurationDocument.empty(),
      {},
      additionalPaths: sharedEditorPreferencePaths,
    );
    await phone.apply(
      document: reset,
      expectedFingerprint: before.fingerprint,
      base: null,
      pending: null,
    );
    expect(await LocalMobileEditorTabSizeRepository().load(), 4);
    expect(
      (await LocalMobileEditorAutosaveRepository().load()).enabled,
      isFalse,
    );
    expect(_editor((await phone.read()).document), isEmpty);
    expect(await prefs.getInt(mobileEditorTabSizeKey), isNull);
    expect(await prefs.getString(mobileEditorAutosaveKey), isNull);
  });
}
