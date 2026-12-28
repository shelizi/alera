import 'dart:convert';

import 'package:alera_web/src/app/page_state.dart';
import 'package:alera_web/src/features/workbench/domain/moved_path.dart';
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

  static String _documentsKey(String runtimeId, String workspaceId) =>
      'documents/$runtimeId/$workspaceId';

  /// Brings back what was open there. [documents] are the files that still hold
  /// unsaved edits.
  void openWorkspace(
    String workspaceId, {
    List<WorkbenchDocument> documents = const [],
  }) {
    final place = state;
    if (place == null || place.workspaceId == workspaceId) return;
    final before = ref
        .read(pageStateStoreProvider)
        .restore(
          _documentsKey(place.runtimeId, workspaceId),
          (value) => [
            for (final open in value as List<Object?>)
              WorkbenchDocument.fromJson(open! as Map<String, Object?>),
          ],
        );
    final open = {...?before, ...documents}.toList();
    _go(
      .new(
        runtimeId: place.runtimeId,
        workspaceId: workspaceId,
        documents: open,
        document: open.lastOrNull,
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
  /// [keepCurrent] says it has to stay. What is not about one file neither
  /// replaces a file nor is replaced by one.
  void openDocument(
    String workspaceId,
    WorkbenchDocument document, {
    bool keepCurrent = false,
  }) {
    final place = state;
    if (place == null || place.workspaceId != workspaceId) return;
    final documents = [...place.documents];
    final open = documents.indexOf(document);
    if (open >= 0) {
      // The branches may have new commits.
      if (document.isComparison) documents[open] = document;
      if (document.line != null && document.isFile) {
        documents[open] = .new(
          path: document.path,
          line: document.line,
          kept: documents[open].kept,
        );
        document = documents[open];
      }
    } else {
      final current = place.document == null
          ? -1
          : documents.indexOf(place.document!);
      if (keepCurrent ||
          current < 0 ||
          !document.isOneFile ||
          !documents[current].isOneFile) {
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

  /// Lets the tab of [document] stay when another file is opened.
  void keepDocument(WorkbenchDocument document) {
    final place = state;
    if (place == null) return;
    _go(
      .new(
        runtimeId: place.runtimeId,
        workspaceId: place.workspaceId,
        tabId: place.tabId,
        documents: [
          for (final open in place.documents)
            open == document && open.isOneFile
                ? .new(
                    path: open.path,
                    area: open.area,
                    commit: open.commit,
                    baseCommit: open.baseCommit,
                    kept: true,
                  )
                : open,
        ],
        document: place.document,
        showDocument: place.showDocument,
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
    if (place.workspaceId case final workspaceId?) {
      ref
          .read(pageStateStoreProvider)
          .write(changedFileKey(place.runtimeId, workspaceId, document), null);
    }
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

  /// Keeps open files open when they, or a folder above them, are renamed.
  /// Closes them when they are deleted, which is a null [to]. A view of changes
  /// stays, because Git still reports the old path.
  void follow(String workspaceId, String from, String? to) {
    final place = state;
    if (place == null || place.workspaceId != workspaceId) return;
    for (final open in place.documents) {
      if (open.isFile && to == null && isPathAtOrIn(open.path, from)) {
        closeDocument(open);
      }
    }
    if (to == null) return;
    WorkbenchDocument moved(WorkbenchDocument open) => open.isFile
        ? .new(
            path: movedPath(open.path, from, to) ?? open.path,
            kept: open.kept,
          )
        : open;
    final current = place.document;
    _go(
      .new(
        runtimeId: place.runtimeId,
        workspaceId: workspaceId,
        tabId: place.tabId,
        documents: [for (final open in place.documents) moved(open)],
        document: current == null ? null : moved(current),
        showDocument: place.showDocument,
      ),
    );
  }

  void close() => _go(null);

  void _go(WorkbenchPlace? place) {
    state = place;
    ref
        .read(workbenchPlaceStoreProvider)
        .write(place == null ? null : jsonEncode(place.toJson()));
    if (place case WorkbenchPlace(
      :final runtimeId,
      :final workspaceId?,
      :final documents,
    )) {
      ref
          .read(pageStateStoreProvider)
          .write(
            _documentsKey(runtimeId, workspaceId),
            documents.isEmpty
                ? null
                : [for (final document in documents) document.toJson()],
          );
    }
  }
}
