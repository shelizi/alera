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

  /// [documents] are the files there that still hold unsaved edits.
  void openWorkspace(
    String workspaceId, {
    List<WorkbenchDocument> documents = const [],
  }) {
    final place = state;
    if (place == null || place.workspaceId == workspaceId) return;
    _go(
      .new(
        runtimeId: place.runtimeId,
        workspaceId: workspaceId,
        documents: documents,
        document: documents.lastOrNull,
      ),
    );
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
        documents: place.documents,
        document: place.document,
      ),
    );
  }

  /// Browsing replaces the file shown last, as a preview tab does, unless
  /// [keepCurrent] says it is being edited.
  void openDocument(
    String workspaceId,
    WorkbenchDocument document, {
    bool keepCurrent = false,
  }) {
    final place = state;
    if (place == null || place.workspaceId != workspaceId) return;
    final documents = [...place.documents];
    if (!documents.contains(document)) {
      final current = place.document == null
          ? -1
          : documents.indexOf(place.document!);
      if (keepCurrent || current < 0) {
        documents.add(document);
      } else {
        documents[current] = document;
      }
    }
    _go(
      .new(
        runtimeId: place.runtimeId,
        workspaceId: workspaceId,
        tabId: place.tabId,
        documents: documents,
        document: document,
        showDocument: true,
      ),
    );
  }

  void closeDocument(WorkbenchDocument document) {
    final place = state;
    if (place == null || !place.documents.contains(document)) return;
    final documents = [
      for (final open in place.documents)
        if (open != document) open,
    ];
    final wasCurrent = place.document == document;
    _go(
      .new(
        runtimeId: place.runtimeId,
        workspaceId: place.workspaceId,
        tabId: place.tabId,
        documents: documents,
        document: wasCurrent ? documents.lastOrNull : place.document,
        showDocument: place.showDocument && !wasCurrent,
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
