import 'dart:async';

import 'package:alera_mobile/src/app/navigation/last_opened_location.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location_coordinator.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location_store.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:shared_preferences/shared_preferences.dart';
import 'package:shared_preferences_platform_interface/in_memory_shared_preferences_async.dart';
import 'package:shared_preferences_platform_interface/shared_preferences_async_platform_interface.dart';

class _MemoryLocationStore implements LastOpenedLocationStore {
  LastOpenedLocation? stored;
  final List<String> events = <String>[];
  Completer<LastOpenedLocation?>? pendingLoad;
  Completer<void>? pendingWrite;

  @override
  Future<LastOpenedLocation?> load() async {
    events.add('load');
    final pending = pendingLoad;
    if (pending != null) {
      return pending.future;
    }
    return stored;
  }

  @override
  Future<void> save(LastOpenedLocation location) async {
    events.add(
      'save:${location.hostId}:${location.section.name}:${location.workspaceId ?? '-'}:${location.tabId ?? '-'}',
    );
    final pending = pendingWrite;
    if (pending != null) {
      await pending.future;
    }
    stored = location;
  }

  @override
  Future<void> clear() async {
    events.add('clear');
    final pending = pendingWrite;
    if (pending != null) {
      await pending.future;
    }
    stored = null;
  }
}

void main() {
  test('LastOpenedLocation validates schema and bounds', () {
    const original = LastOpenedLocation(
      hostId: 'host-1',
      runtimeId: 'runtime-1',
      section: MobileHostSection.agents,
      workspaceId: 'workspace-1',
      tabId: 'tab-2',
    );
    expect(LastOpenedLocation.tryFromJson(original.toJson()), original);

    expect(
      LastOpenedLocation.tryFromJson(<String, Object?>{
        ...original.toJson(),
        'version': 2,
      }),
      isNull,
    );
    expect(
      LastOpenedLocation.tryFromJson(<String, Object?>{
        'version': 1,
        'hostId': '',
        'runtimeId': 'runtime-1',
      }),
      isNull,
    );
    expect(
      LastOpenedLocation.tryFromJson(<String, Object?>{
        'version': 1,
        'hostId': 'a' * (LastOpenedLocation.maxIdentityLength + 1),
        'runtimeId': 'runtime-1',
      }),
      isNull,
    );
    expect(
      LastOpenedLocation.tryFromJson(<String, Object?>{
        'version': 1,
        'hostId': 'host-1',
        'runtimeId': 'runtime-1',
        'section': 'unknown',
        'tabId': 'orphan-tab',
      }),
      const LastOpenedLocation(
        hostId: 'host-1',
        runtimeId: 'runtime-1',
        section: MobileHostSection.workspaces,
      ),
    );
  });

  test('a place kept in the former Tabs section leads to the Agents', () {
    expect(
      LastOpenedLocation.tryFromJson(const {
        'version': LastOpenedLocation.schemaVersion,
        'hostId': 'host-1',
        'runtimeId': 'runtime-1',
        'section': 'tabs',
      })!.section,
      MobileHostSection.agents,
    );
  });

  test('SharedPreferencesLastOpenedLocationStore round-trips and handles corrupt data', () async {
    SharedPreferencesAsyncPlatform.instance =
        InMemorySharedPreferencesAsync.empty();
    final prefs = SharedPreferencesAsync();
    final store = SharedPreferencesLastOpenedLocationStore(preferences: prefs);

    expect(await store.load(), isNull);

    const location = LastOpenedLocation(
      hostId: 'host-1',
      runtimeId: 'runtime-1',
      section: MobileHostSection.chat,
      workspaceId: 'ws-1',
      tabId: 'tab-1',
    );
    await store.save(location);
    expect(await store.load(), location);

    await prefs.setString(lastOpenedLocationPreferenceKey, '{broken');
    expect(await store.load(), isNull);

    await store.clear();
    expect(await store.load(), isNull);
  });

  test(
    'coordinator deduplicates writes and serializes updates in order',
    () async {
      final store = _MemoryLocationStore();
      final coordinator = LastOpenedLocationCoordinator(store);

      coordinator.recordHost(
        hostId: 'h1',
        runtimeId: 'r1',
        section: MobileHostSection.workspaces,
      );
      coordinator.recordHost(
        hostId: 'h1',
        runtimeId: 'r1',
        section: MobileHostSection.workspaces,
      );
      await coordinator.pendingWrites;
      expect(store.events, <String>['save:h1:workspaces:-:-']);

      store.pendingWrite = Completer<void>();
      coordinator.recordHost(
        hostId: 'h1',
        runtimeId: 'r1',
        section: MobileHostSection.agents,
      );
      coordinator.recordWorkspace(
        hostId: 'h1',
        workspaceId: 'ws-1',
        tabId: 't1',
      );
      coordinator.recordWorkspace(
        hostId: 'h1',
        workspaceId: 'ws-1',
        tabId: 't2',
      );

      await Future<void>.delayed(Duration.zero);
      expect(store.events, <String>[
        'save:h1:workspaces:-:-',
        'save:h1:agents:-:-',
      ]);

      store.pendingWrite!.complete();
      store.pendingWrite = null;
      await coordinator.pendingWrites;
      expect(store.events, <String>[
        'save:h1:workspaces:-:-',
        'save:h1:agents:-:-',
        'save:h1:agents:ws-1:t1',
        'save:h1:agents:ws-1:t2',
      ]);
      expect(
        store.stored,
        const LastOpenedLocation(
          hostId: 'h1',
          runtimeId: 'r1',
          section: MobileHostSection.agents,
          workspaceId: 'ws-1',
          tabId: 't2',
        ),
      );
    },
  );

  test('user navigation supersedes an in-flight loadForRestore', () async {
    final store = _MemoryLocationStore()
      ..pendingLoad = Completer<LastOpenedLocation?>();
    final coordinator = LastOpenedLocationCoordinator(store);
    final token = coordinator.beginRestore();

    final loading = coordinator.loadForRestore(token);
    coordinator.recordHost(
      hostId: 'h2',
      runtimeId: 'r2',
      section: MobileHostSection.quotas,
    );
    expect(coordinator.isRestoreActive(token), isFalse);

    store.pendingLoad!.complete(
      const LastOpenedLocation(
        hostId: 'h1',
        runtimeId: 'r1',
        section: MobileHostSection.agents,
      ),
    );
    expect(await loading, isNull);
    await coordinator.pendingWrites;
    expect(
      coordinator.current,
      const LastOpenedLocation(
        hostId: 'h2',
        runtimeId: 'r2',
        section: MobileHostSection.quotas,
      ),
    );
  });

  test('clearIfHost only clears matching host', () async {
    final store = _MemoryLocationStore()
      ..stored = const LastOpenedLocation(
        hostId: 'h1',
        runtimeId: 'r1',
        section: MobileHostSection.workspaces,
      );
    final coordinator = LastOpenedLocationCoordinator(store);

    await coordinator.clearIfHost('h2');
    expect(store.stored, isNotNull);

    await coordinator.clearIfHost('h1');
    expect(store.stored, isNull);
  });
}
