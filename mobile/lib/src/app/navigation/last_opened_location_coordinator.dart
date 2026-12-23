import 'dart:async';

import 'package:alera_mobile/src/app/navigation/last_opened_location.dart';
import 'package:alera_mobile/src/app/navigation/last_opened_location_store.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'last_opened_location_coordinator.g.dart';

@Riverpod(keepAlive: true)
LastOpenedLocationStore lastOpenedLocationStore(Ref ref) =>
    SharedPreferencesLastOpenedLocationStore();

@Riverpod(keepAlive: true)
LastOpenedLocationCoordinator lastOpenedLocationCoordinator(Ref ref) =>
    LastOpenedLocationCoordinator(ref.watch(lastOpenedLocationStoreProvider));

/// Serializes persistence of the last primary mobile location and coordinates
/// cancellation when user navigation or a push notification supersedes restore.
class LastOpenedLocationCoordinator(final LastOpenedLocationStore _store) {
  LastOpenedLocation? _current;
  bool _hasKnownPersisted = false;
  LastOpenedLocation? _lastPersisted;
  int _mutationEpoch = 0;
  int _restoreEpoch = 0;
  Future<void> _writeQueue = Future<void>.value();

  LastOpenedLocation? get current => _current;

  /// Exposed for tests awaiting serialized disk writes.
  Future<void> get pendingWrites => _writeQueue;

  int beginRestore() => ++_restoreEpoch;

  bool isRestoreActive(int token) => token == _restoreEpoch;

  void cancelRestore() {
    _restoreEpoch += 1;
  }

  void completeRestore(int token) {
    if (token == _restoreEpoch) {
      _restoreEpoch += 1;
    }
  }

  Future<LastOpenedLocation?> loadForRestore(int token) async {
    final startMutationEpoch = _mutationEpoch;
    final loaded = await _store.load();
    if (startMutationEpoch != _mutationEpoch || !isRestoreActive(token)) {
      return null;
    }
    _current = loaded;
    _hasKnownPersisted = true;
    _lastPersisted = loaded;
    return loaded;
  }

  void recordHost({
    required String hostId,
    required String runtimeId,
    required MobileHostSection section,
  }) {
    if (!LastOpenedLocation.isValidId(hostId) ||
        !LastOpenedLocation.isValidId(runtimeId)) {
      return;
    }
    _update(
      LastOpenedLocation(
        hostId: hostId,
        runtimeId: runtimeId,
        section: section,
      ),
    );
  }

  void recordWorkspace({
    required String hostId,
    required String workspaceId,
    String? tabId,
  }) {
    if (!LastOpenedLocation.isValidId(hostId) ||
        !LastOpenedLocation.isValidId(workspaceId)) {
      return;
    }
    final normalizedTabId = LastOpenedLocation.isValidId(tabId) ? tabId : null;
    final previous = _current?.hostId == hostId ? _current : null;
    _update(
      LastOpenedLocation(
        hostId: hostId,
        runtimeId: previous?.runtimeId ?? hostId,
        section: previous?.section ?? MobileHostSection.workspaces,
        workspaceId: workspaceId,
        tabId: normalizedTabId,
      ),
    );
  }

  void clear() {
    _mutationEpoch += 1;
    _restoreEpoch += 1;
    _current = null;
    if (_hasKnownPersisted && _lastPersisted == null) {
      return;
    }
    _hasKnownPersisted = true;
    _lastPersisted = null;
    _enqueue(_store.clear);
  }

  Future<void> clearIfHost(String hostId) async {
    if (!LastOpenedLocation.isValidId(hostId)) {
      return;
    }
    final startMutationEpoch = _mutationEpoch;
    final existing = _current ?? await _store.load();
    if (startMutationEpoch != _mutationEpoch) {
      return;
    }
    if (existing?.hostId == hostId) {
      clear();
      await _writeQueue;
    }
  }

  void _update(LastOpenedLocation next) {
    _mutationEpoch += 1;
    _restoreEpoch += 1;
    _current = next;
    if (_hasKnownPersisted && _lastPersisted == next) {
      return;
    }
    _hasKnownPersisted = true;
    _lastPersisted = next;
    _enqueue(() => _store.save(next));
  }

  void _enqueue(Future<void> Function() action) {
    _writeQueue = _writeQueue.then((_) => action());
    unawaited(_writeQueue);
  }
}
