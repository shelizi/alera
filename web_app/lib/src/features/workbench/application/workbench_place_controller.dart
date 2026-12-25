import 'dart:convert';

import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'workbench_place_controller.g.dart';

/// `main` supplies the browser store, which only compiles for the web.
@Riverpod(keepAlive: true)
WorkbenchPlaceStore workbenchPlaceStore(Ref ref) =>
    throw UnimplementedError('Override workbenchPlaceStoreProvider.');

@Riverpod(keepAlive: true)
class WorkbenchPlaceController extends _$WorkbenchPlaceController {
  @override
  WorkbenchPlace? build() {
    final saved = ref.watch(workbenchPlaceStoreProvider).read();
    if (saved == null) return null;
    try {
      return .fromJson(jsonDecode(saved) as Map<String, Object?>);
    } on Object {
      return null;
    }
  }

  /// Opening the Host that is already open keeps its workspace and terminal.
  void openHost(String runtimeId) {
    if (state?.runtimeId != runtimeId) _go(.new(runtimeId: runtimeId));
  }

  void openWorkspace(String workspaceId) {
    final place = state;
    if (place == null || place.workspaceId == workspaceId) return;
    _go(.new(runtimeId: place.runtimeId, workspaceId: workspaceId));
  }

  void openTerminal(String workspaceId, String tabId) {
    final place = state;
    // A terminal can finish opening after the user has moved on.
    if (place == null || place.workspaceId != workspaceId) return;
    _go(
      .new(
        runtimeId: place.runtimeId,
        workspaceId: workspaceId,
        tabId: tabId,
        document: place.document,
      ),
    );
  }

  /// Replaces the document that is already open, as a preview tab does.
  void openDocument(String workspaceId, WorkbenchDocument document) {
    final place = state;
    if (place == null || place.workspaceId != workspaceId) return;
    _go(
      .new(
        runtimeId: place.runtimeId,
        workspaceId: workspaceId,
        tabId: place.tabId,
        document: document,
        showDocument: true,
      ),
    );
  }

  void closeDocument() {
    final place = state;
    if (place == null || place.document == null) return;
    _go(
      .new(
        runtimeId: place.runtimeId,
        workspaceId: place.workspaceId,
        tabId: place.tabId,
      ),
    );
  }

  void close() => _go(null);

  void _go(WorkbenchPlace? place) {
    state = place;
    ref
        .read(workbenchPlaceStoreProvider)
        .write(place == null ? null : jsonEncode(place.toJson()));
  }
}
