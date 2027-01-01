part of 'workspace_file_service.dart';

class EditorSessionRegistry extends ChangeNotifier
    implements WorkbenchReplaceableTabEditorSessions {
  final Map<String, EditorDocumentSession> _documents =
      <String, EditorDocumentSession>{};
  final Map<String, EditorSessionHandle> _sessions =
      <String, EditorSessionHandle>{};
  // A transient mount/edit/unmount must invalidate an in-flight fallback.
  int _mcpObservationEpoch = 0;
  int get mcpObservationEpoch => _mcpObservationEpoch;

  /// Raised when the selection of a mounted editor changes.
  final ValueNotifier<int> viewRevision = ValueNotifier<int>(0);

  EditorSelectionView? editorViewFor(String tabId) =>
      _sessions[tabId]?.view?.call();

  final Map<
    String,
    ({WorkspaceEditorRevealTarget target, Completer<bool> done})
  >
  _pendingRevealAcks = {};
  final Map<String, _EditorDocumentPath> _pathByTabId =
      <String, _EditorDocumentPath>{};
  final Map<_EditorDocumentPath, Set<String>> _tabIdsByPath =
      <_EditorDocumentPath, Set<String>>{};
  final Map<_EditorDocumentPath, _EditorPathChangeNotifier> _pathNotifiers =
      <_EditorDocumentPath, _EditorPathChangeNotifier>{};
  EditorDocumentSession documentFor(String tabId) {
    return _documents.putIfAbsent(
      tabId,
      () => EditorDocumentSession(onChanged: () => _documentChanged(tabId)),
    );
  }

  Listenable documentChangesForPath({
    required String workspacePath,
    required String relativePath,
  }) {
    final path = _EditorDocumentPath(workspacePath, relativePath);
    return _pathNotifiers.putIfAbsent(path, _EditorPathChangeNotifier.new);
  }

  void notifyExternalFileChanges({
    required String workspacePath,
    required Iterable<String> relativePaths,
  }) {
    final paths = relativePaths.toSet();
    if (paths.contains('')) {
      // A root sentinel means path detail was lost (rescan/overflow).
      // Snapshot keys because listeners may unregister during notification.
      final workspacePaths = _pathNotifiers.keys
          .where((path) => path.workspacePath == workspacePath)
          .toList(growable: false);
      for (final path in workspacePaths) {
        _pathNotifiers[path]?.notifyListeners();
      }
      return;
    }
    for (final relativePath in paths) {
      _pathNotifiers[_EditorDocumentPath(workspacePath, relativePath)]
          ?.notifyListeners();
    }
  }

  void register(String tabId, EditorSessionHandle handle) {
    _sessions[tabId] = handle;
    _mcpObservationEpoch++;
    if (_pendingProposals.remove(tabId) case (final target, final proposal)) {
      scheduleMicrotask(() => showProposal(target, proposal));
    }
  }

  void unregister(String tabId, EditorSessionHandle handle) {
    if (identical(_sessions[tabId], handle)) {
      _sessions.remove(tabId);
      _mcpObservationEpoch++;
    }
  }

  @override
  bool isDirty(String tabId) {
    return _sessions[tabId]?.isDirty() ?? _documents[tabId]?.isDirty ?? false;
  }

  Future<void> save(String tabId) async {
    await _sessions[tabId]?.save();
  }

  /// Set by the app, so that every path that ends the process asks first.
  Future<bool> Function()? exitConfirmation;

  Future<bool> confirmExit() async => await exitConfirmation?.call() ?? true;

  /// File names, by tab, whose edits would be lost when the process ends.
  /// Scratch documents have no workspace path and their drafts are kept on disk.
  Map<String, String> unsavedFiles() {
    return <String, String>{
      for (final tabId in <String>{..._documents.keys, ..._sessions.keys})
        if (_documents[tabId] case final document?
            when document.workspacePath != null && isDirty(tabId))
          tabId: p.basename(document.relativePath ?? tabId),
    };
  }

  /// Saves one tab, also when its editor is not mounted.
  Future<void> saveTab(
    String tabId,
    WorkspaceFileService workspaceFiles,
  ) async {
    final session = _sessions[tabId];
    if (session != null) {
      await session.save();
      return;
    }
    await _writeUnmounted(_documents[tabId], workspaceFiles);
  }

  Future<bool> _writeUnmounted(
    EditorDocumentSession? document,
    WorkspaceFileService workspaceFiles,
  ) async {
    if (document == null ||
        !document.isDirty ||
        !document.canSave ||
        document.workspacePath == null ||
        document.relativePath == null) {
      return false;
    }
    final saved = await workspaceFiles.writeEditorTextFile(
      workspacePath: document.workspacePath!,
      relativePath: document.relativePath!,
      currentDisplayContent: document.currentText ?? '',
      originalRawContent: document.loadedRawText,
      originalDisplayContent: document.loadedText,
      expectedContentToken: document.contentToken,
      overwriteIfChanged: false,
      tabSize: document.tabSize,
      encoding: document.encoding!,
    );
    document.acceptSaved(saved);
    return true;
  }

  /// What each change that was asked for is about, until its tab is closed.
  final editTargets = <String, EditorEditTarget>{};

  /// Told when a tab is closed.
  final closedListeners = <void Function(String tabId)>[];

  final _pendingProposals =
      <String, (EditorEditTarget, ManagementEditProposal)>{};

  /// Shows [proposal] now, or once the editor of its tab is there.
  void showProposal(EditorEditTarget target, ManagementEditProposal proposal) {
    final show = _sessions[target.tabId]?.showProposal;
    if (show != null) {
      show(target, proposal);
    } else {
      _pendingProposals[target.tabId] = (target, proposal);
    }
  }

  Future<void> runNavigationCommand(
    String tabId,
    EditorSessionNavigationCommand command,
  ) async {
    await _sessions[tabId]?.runNavigationCommand?.call(command);
  }

  void reload(String tabId) {
    if (isDirty(tabId)) {
      return;
    }
    final handle = _sessions[tabId];
    final reload = handle?.reload;
    if (reload != null) {
      reload();
      return;
    }
    _documents[tabId]?.clearSnapshot();
  }

  Future<int> saveAll(WorkspaceFileService workspaceFiles) async {
    var savedCount = 0;
    final liveSessionIds = _sessions.keys.toList(growable: false);
    for (final tabId in liveSessionIds) {
      if (!isDirty(tabId)) {
        continue;
      }
      await _sessions[tabId]?.save();
      if (!isDirty(tabId)) {
        savedCount += 1;
      }
    }
    for (final entry in _documents.entries) {
      if (!_sessions.containsKey(entry.key) &&
          await _writeUnmounted(entry.value, workspaceFiles)) {
        savedCount += 1;
      }
    }
    return savedCount;
  }

  Future<void> discard(String tabId) async {
    await _sessions[tabId]?.discard();
  }

  List<String> dirtyPathsFor({
    required String workspacePath,
    required Iterable<String> relativePaths,
  }) {
    final candidates = relativePaths.toSet();
    final dirtyPaths = <String>{};
    for (final entry in _documents.entries) {
      final tabId = entry.key;
      final document = entry.value;
      final relativePath = document.relativePath;
      if (document.workspacePath != workspacePath ||
          relativePath == null ||
          !candidates.contains(relativePath)) {
        continue;
      }
      if (isDirty(tabId)) {
        dirtyPaths.add(relativePath);
      }
    }
    final sorted = dirtyPaths.toList()..sort();
    return sorted;
  }

  /// Native Cut/move can relocate a saved tab without notifying its editor.
  /// Block a file or folder if it contains any open editor path.
  bool hasOpenFilesUnder({
    required String workspacePath,
    required Iterable<String> relativePaths,
  }) {
    final roots = <String>[
      for (final relative in relativePaths)
        p.normalize(
          p.join(workspacePath, relative.replaceAll('/', p.separator)),
        ),
    ];
    if (roots.isEmpty) return false;
    for (final document in _documents.values) {
      final path = document.relativePath;
      final workspace = document.workspacePath;
      if (path == null || workspace == null) continue;
      final openPath = p.normalize(p.join(workspace, path));
      if (roots.any(
        (source) => p.equals(source, openPath) || p.isWithin(source, openPath),
      )) {
        return true;
      }
    }
    return false;
  }

  String? dirtyTextForPath({
    required String workspacePath,
    required String relativePath,
  }) {
    final path = _EditorDocumentPath(workspacePath, relativePath);
    final tabIds = _tabIdsByPath[path];
    if (tabIds == null) {
      return null;
    }
    for (final tabId in tabIds) {
      final document = _documents[tabId];
      if (document == null || document.loadError != null || !isDirty(tabId)) {
        continue;
      }
      final currentText = document.currentText;
      if (currentText != null) {
        return currentText;
      }
      final snapshotText = _sessions[tabId]?.snapshotText;
      if (snapshotText != null) {
        return snapshotText();
      }
    }
    return null;
  }

  /// Distinguish absence of unsaved edits from a dirty buffer that cannot
  /// be inspected. A preview fallback must not silently read older disk text.
  ({bool hasDirty, String? text}) dirtySnapshotForMcpPath({
    required String workspacePath,
    required String relativePath,
  }) {
    final ids = _tabIdsByPath[_EditorDocumentPath(workspacePath, relativePath)];
    final dirty =
        ids?.where(isDirty).toList(growable: false) ?? const <String>[];
    if (dirty.isEmpty) return (hasDirty: false, text: null);
    if (dirty.length != 1) return (hasDirty: true, text: null);
    final snapshot = snapshotForMcp(dirty.single);
    return (
      hasDirty: true,
      text: snapshot?.dirty == true ? snapshot?.text : null,
    );
  }

  /// Exact registered buffer; never opens, saves, focuses or creates a document.
  /// Native-backed unmounted buffers without a retained snapshot are unavailable.
  ({String text, bool dirty})? snapshotForMcp(String tabId) {
    final document = _documents[tabId];
    if (document == null ||
        !document.hasSnapshot ||
        document.loadError != null) {
      return null;
    }
    final session = _sessions[tabId];
    if (session?.isReadyForMcpRead?.call() == false) return null;
    final text = session?.snapshotText?.call() ?? document.currentText;
    if (text == null) return null;
    return (text: text, dirty: session?.isDirty() ?? document.isDirty);
  }

  /// A mounted, loading, failed or dirty-but-unretained buffer is never a
  /// disk fallback. The exact document identity must match the registered Tab.
  ({
    String? text,
    bool dirty,
    bool mayReadSource,
    native.WorkspaceTextEncoding? requestedEncoding,
  })
  probeMcpEditorTab({
    required String tabId,
    required String? workspacePath,
    required String? relativePath,
  }) {
    final document = _documents[tabId];
    final session = _sessions[tabId];
    final unavailable = (
      text: null,
      dirty: false,
      mayReadSource: false,
      requestedEncoding: document?.requestedEncoding,
    );
    if (document != null &&
        (document.workspacePath != workspacePath ||
            document.relativePath != relativePath) &&
        (document.workspacePath != null ||
            document.relativePath != null ||
            document.hasSnapshot ||
            session != null)) {
      return unavailable;
    }
    if (session != null && session.isReadyForMcpRead?.call() != true)
      return unavailable;
    final snapshot = snapshotForMcp(tabId);
    if (snapshot != null)
      return (
        text: snapshot.text,
        dirty: snapshot.dirty,
        mayReadSource: false,
        requestedEncoding: document?.requestedEncoding,
      );
    if (session != null || document?.loadError != null || isDirty(tabId))
      return unavailable;
    return (
      text: null,
      dirty: false,
      mayReadSource: true,
      requestedEncoding: document?.requestedEncoding,
    );
  }

  void reveal(String tabId, WorkspaceEditorRevealTarget target) {
    final handle = _sessions[tabId];
    final reveal = handle?.reveal;
    if (reveal != null) {
      reveal(target);
      return;
    }
    documentFor(tabId).pendingReveal = target;
  }

  /// MCP must not acknowledge a line-navigation request merely because a Tab
  /// was selected. An unloaded editor can defer the reveal until its document
  /// and scroll viewport exist; only the mounted editor can confirm success.
  Future<bool> revealAndWait(
    String tabId,
    WorkspaceEditorRevealTarget target, {
    Duration timeout = const Duration(seconds: 8),
  }) async {
    final previous = _pendingRevealAcks.remove(tabId);
    if (previous != null && !previous.done.isCompleted) {
      previous.done.complete(false);
    }
    final done = Completer<bool>();
    _pendingRevealAcks[tabId] = (target: target, done: done);
    try {
      reveal(tabId, target);
      return await done.future.timeout(timeout, onTimeout: () => false);
    } finally {
      final pending = _pendingRevealAcks[tabId];
      if (pending != null && identical(pending.target, target)) {
        _pendingRevealAcks.remove(tabId);
        final document = _documents[tabId];
        if (document != null && identical(document.pendingReveal, target)) {
          document.pendingReveal = null;
        }
      }
    }
  }

  /// Called only after the actual Editor has accepted (or definitively failed)
  /// its scroll request. Stale callbacks cannot complete a newer navigation.
  void completeReveal(
    String tabId,
    WorkspaceEditorRevealTarget target, {
    required bool applied,
  }) {
    final pending = _pendingRevealAcks[tabId];
    if (pending == null ||
        !identical(pending.target, target) ||
        pending.done.isCompleted) {
      return;
    }
    pending.done.complete(applied);
  }

  WorkspaceEditorRevealTarget? takePendingReveal(String tabId) {
    final document = _documents[tabId];
    final target = document?.pendingReveal;
    if (document != null) {
      document.pendingReveal = null;
    }
    return target;
  }

  Future<void> reloadCleanFiles({
    required String workspacePath,
    required Iterable<String> relativePaths,
  }) async {
    final candidates = relativePaths.toSet();
    for (final entry in _documents.entries) {
      final tabId = entry.key;
      final document = entry.value;
      final relativePath = document.relativePath;
      if (document.workspacePath != workspacePath ||
          relativePath == null ||
          !candidates.contains(relativePath) ||
          isDirty(tabId)) {
        continue;
      }
      final handle = _sessions[tabId];
      final reload = handle?.reload;
      if (reload != null) {
        await reload();
      } else {
        document.clearSnapshot();
      }
    }
  }

  Future<void> reloadExternallyChangedCleanFiles({
    required WorkspaceFileService workspaceFiles,
    required String workspacePath,
    required Iterable<String> relativePaths,
    bool Function()? isCurrent,
  }) async {
    if (isCurrent?.call() == false) return;
    final candidates = relativePaths.toSet();
    final reconcileAll = candidates.contains('');
    final observedTokens = <String, String?>{};
    // Awaiting disk metadata or a reload can allow tabs to close, move,
    // or open. Do not hold a live map iterator across those awaits.
    final documents = _documents.entries.toList(growable: false);
    for (final entry in documents) {
      if (isCurrent?.call() == false) return;
      final tabId = entry.key;
      final document = entry.value;
      final relativePath = document.relativePath;
      if (!identical(_documents[tabId], document) ||
          document.workspacePath != workspacePath ||
          relativePath == null ||
          (!reconcileAll && !candidates.contains(relativePath)) ||
          isDirty(tabId)) {
        continue;
      }
      final diskToken = observedTokens.containsKey(relativePath)
          ? observedTokens[relativePath]
          : await workspaceFiles.contentTokenForFile(
              workspacePath: workspacePath,
              relativePath: relativePath,
            );
      // A workspace may have been retired during disk IO. Do not dispatch
      // a reload or scan more documents for a stale watcher.
      if (isCurrent?.call() == false) return;
      observedTokens[relativePath] = diskToken;

      // A watcher also observes Alera's own writes. A successful save already
      // adopts the new token, so an equal token is not an external change and
      // must not reset the editor/undo state.
      if (diskToken == null || diskToken == document.contentToken) {
        continue;
      }
      // The editor may have become dirty while the async metadata lookup ran.
      if (!identical(_documents[tabId], document) ||
          isDirty(tabId) ||
          document.workspacePath != workspacePath ||
          document.relativePath != relativePath) {
        continue;
      }
      final handle = _sessions[tabId];
      final reload = handle?.reload;
      if (reload != null) {
        await reload();
      } else {
        document.clearSnapshot();
      }
    }
  }

  void updateDocumentPathsAfterMove({
    required String workspacePath,
    required String oldRelativePath,
    required String newRelativePath,
  }) {
    for (final document in _documents.values) {
      if (document.workspacePath != workspacePath ||
          document.relativePath == null) {
        continue;
      }
      final nextPath = _replacePathPrefix(
        path: document.relativePath!,
        oldPath: oldRelativePath,
        newPath: newRelativePath,
      );
      if (nextPath != null) {
        document.attachFile(
          workspacePath: workspacePath,
          relativePath: nextPath,
        );
      }
    }
  }

  @override
  void forget(String tabId) {
    editTargets.removeWhere((_, target) => target.tabId == tabId);
    _pendingProposals.remove(tabId);
    for (final listener in [...closedListeners]) {
      listener(tabId);
    }
    final pendingReveal = _pendingRevealAcks.remove(tabId);
    if (pendingReveal != null && !pendingReveal.done.isCompleted) {
      pendingReveal.done.complete(false);
    }
    final hadSession = _sessions.remove(tabId) != null;
    final hadDocument = _documents.remove(tabId) != null;
    final path = _pathByTabId.remove(tabId);
    if (path != null) {
      final tabIds = _tabIdsByPath[path];
      tabIds?.remove(tabId);
      if (tabIds?.isEmpty ?? false) {
        _tabIdsByPath.remove(path);
      }
      _pathNotifiers[path]?.notifyListeners();
      _maybeReleasePathNotifier(path);
    }
    if (hadSession || hadDocument) {
      _mcpObservationEpoch++;
      notifyListeners();
    }
  }

  /// Drops a path notifier once nothing references its path anymore.
  ///
  /// Without this the map grows with every file ever opened for the lifetime
  /// of the session. A notifier still held by a mounted viewer keeps its
  /// listeners, so it stays; a rebuilt viewer obtains a fresh one through
  /// [documentChangesForPath].
  void _maybeReleasePathNotifier(_EditorDocumentPath path) {
    final notifier = _pathNotifiers[path];
    if (notifier == null ||
        notifier.hasActiveListeners ||
        _tabIdsByPath.containsKey(path)) {
      return;
    }
    _pathNotifiers.remove(path);
  }

  void _documentChanged(String tabId) {
    final document = _documents[tabId];
    if (document == null) {
      return;
    }
    final previousPath = _pathByTabId[tabId];
    _mcpObservationEpoch++;
    final nextPath = switch ((document.workspacePath, document.relativePath)) {
      (final String workspacePath, final String relativePath) =>
        _EditorDocumentPath(workspacePath, relativePath),
      _ => null,
    };
    if (previousPath != nextPath) {
      if (previousPath != null) {
        final previousTabIds = _tabIdsByPath[previousPath];
        previousTabIds?.remove(tabId);
        if (previousTabIds?.isEmpty ?? false) {
          _tabIdsByPath.remove(previousPath);
        }
        _pathNotifiers[previousPath]?.notifyListeners();
        _maybeReleasePathNotifier(previousPath);
      }
      if (nextPath != null) {
        _pathByTabId[tabId] = nextPath;
        _tabIdsByPath.putIfAbsent(nextPath, () => <String>{}).add(tabId);
      } else {
        _pathByTabId.remove(tabId);
      }
    }
    if (nextPath != null) {
      _pathNotifiers[nextPath]?.notifyListeners();
    }
    notifyListeners();
  }

  String? _replacePathPrefix({
    required String path,
    required String oldPath,
    required String newPath,
  }) {
    if (path == oldPath) {
      return newPath;
    }
    final prefix = '$oldPath/';
    if (!path.startsWith(prefix)) {
      return null;
    }
    return '$newPath/${path.substring(prefix.length)}';
  }
}

/// Exposes the protected listener count so the registry can drop notifiers
/// nobody references anymore.
class _EditorPathChangeNotifier extends ChangeNotifier {
  bool get hasActiveListeners => hasListeners;
}

class const _EditorDocumentPath(
  final String workspacePath,
  final String relativePath,
) {
  @override
  bool operator ==(Object other) {
    return other is _EditorDocumentPath &&
        other.workspacePath == workspacePath &&
        other.relativePath == relativePath;
  }

  @override
  int get hashCode => Object.hash(workspacePath, relativePath);
}

class const EditorSessionHandle({
  required final bool Function() isDirty,
  required final Future<void> Function() save,
  required final Future<void> Function() discard,
  final String Function()? snapshotText,
  final bool Function()? isReadyForMcpRead,
  final void Function(WorkspaceEditorRevealTarget target)? reveal,
  final Future<void> Function()? reload,
  final Future<void> Function(EditorSessionNavigationCommand command)?
  runNavigationCommand,
  final EditorSelectionView Function()? view,
  final void Function(EditorEditTarget target, ManagementEditProposal proposal)?
  showProposal,
});

/// The selection and the visible lines of an editor, counted from 1.
typedef EditorSelectionView = ({
  int? selectionStart,
  int? selectionEnd,
  String selection,
  int? startOffset,
  int? endOffset,
  int? cursorLine,
  int? visibleStart,
  int? visibleEnd,
});

enum EditorSessionNavigationCommand {
  goToDefinition,
  goToImplementation,
  findReferences,
  editorAssist,
}

/// The text a change was asked about: offsets into [text] when it was asked.
class const EditorEditTarget({
  required final String tabId,
  required final String workspaceId,
  required final String path,
  required final String absolutePath,
  required final int start,
  required final int end,
  required final String text,
}) {
  String get original => text.substring(start, end);
}

class const WorkspaceEditorRevealTarget({
  required final int line,
  required final int column,
  required final int matchLength,
});

/// Where the user left an editor tab, so switching back does not jump to the
/// top. Offsets are editor display offsets, clamped again on restore.
class const EditorViewState({
  final double? verticalOffset,
  final double? horizontalOffset,
  final int? selectionBase,
  final int? selectionExtent,
});

class EditorDocumentSession({final VoidCallback? _onChanged}) {
  EditorViewState? viewState;
  String? workspacePath;
  String? relativePath;
  String? loadedRawText;
  String? loadedText;
  String? currentText;
  String? sharedScratchSyncedContent;
  String? contentToken;
  Object? loadError;
  WorkspaceEditorRevealTarget? pendingReveal;
  native.WorkspaceTextEncoding? requestedEncoding;
  native.WorkspaceTextEncoding? encoding;
  int tabSize = 4;
  bool nativeBacked = false;
  int loadedDocumentVersion = 0;
  int currentDocumentVersion = 0;

  bool get hasSnapshot =>
      nativeBacked || currentText != null || loadError != null;

  bool get canSave =>
      (nativeBacked || loadedText != null) &&
      loadError == null &&
      encoding != null;

  bool get isDirty => nativeBacked
      ? currentDocumentVersion != loadedDocumentVersion
      : loadedText != null && currentText != loadedText;

  void attachFile({
    required String workspacePath,
    required String relativePath,
  }) {
    if (this.workspacePath == workspacePath &&
        this.relativePath == relativePath) {
      return;
    }
    this.workspacePath = workspacePath;
    this.relativePath = relativePath;
    _notifyChanged();
  }

  void acceptUntitled(String text) {
    workspacePath = null;
    relativePath = null;
    loadedRawText = '';
    loadedText = '';
    currentText = text;
    sharedScratchSyncedContent = null;
    contentToken = null;
    encoding = native.WorkspaceTextEncoding.utf8;
    loadError = null;
    nativeBacked = false;
    loadedDocumentVersion = 0;
    currentDocumentVersion = 0;
    _notifyChanged();
  }

  void setSharedScratchSyncedContent(String? text) {
    sharedScratchSyncedContent = text;
  }

  bool matchesSharedScratchSyncedContent(String text) {
    return sharedScratchSyncedContent != null &&
        sharedScratchSyncedContent == text;
  }

  void acceptLoaded(
    native.WorkspaceEditorTextFile file, {
    int tabSize = 4,
    native.WorkspaceTextEncoding? requestedEncoding,
  }) {
    this.tabSize = tabSize;
    this.requestedEncoding = requestedEncoding;
    encoding = file.encoding;
    loadedRawText = file.rawContent;
    loadedText = file.displayContent;
    currentText = loadedText;
    contentToken = file.contentToken;
    loadError = null;
    nativeBacked = false;
    loadedDocumentVersion = 0;
    currentDocumentVersion = 0;
    _notifyChanged();
  }

  void acceptNativeLoaded({
    required native.WorkspaceTextEncoding encoding,
    required String contentToken,
    required int documentVersion,
    int tabSize = 4,
    native.WorkspaceTextEncoding? requestedEncoding,
  }) {
    this.tabSize = tabSize;
    this.requestedEncoding = requestedEncoding;
    this.encoding = encoding;
    loadedRawText = null;
    loadedText = null;
    currentText = null;
    this.contentToken = contentToken;
    nativeBacked = true;
    loadedDocumentVersion = documentVersion;
    currentDocumentVersion = documentVersion;
    loadError = null;
    _notifyChanged();
  }

  void acceptSaved(native.WorkspaceEditorTextFile file, {int? tabSize}) {
    acceptLoaded(
      file,
      tabSize: tabSize ?? this.tabSize,
      requestedEncoding: requestedEncoding,
    );
  }

  void acceptNativeSaved({
    required native.WorkspaceTextEncoding encoding,
    required String contentToken,
    required int savedDocumentVersion,
    required int currentDocumentVersion,
    int? tabSize,
  }) {
    this.tabSize = tabSize ?? this.tabSize;
    this.encoding = encoding;
    loadedRawText = null;
    loadedText = null;
    currentText = null;
    this.contentToken = contentToken;
    nativeBacked = true;
    loadedDocumentVersion = savedDocumentVersion;
    this.currentDocumentVersion = currentDocumentVersion;
    loadError = null;
    _notifyChanged();
  }

  void acceptLoadError(Object error) {
    loadedRawText = null;
    loadedText = null;
    currentText = null;
    contentToken = null;
    encoding = null;
    nativeBacked = false;
    loadedDocumentVersion = 0;
    currentDocumentVersion = 0;
    loadError = error;
    _notifyChanged();
  }

  void clearSnapshot() {
    viewState = null;
    loadedRawText = null;
    loadedText = null;
    currentText = null;
    contentToken = null;
    requestedEncoding = null;
    encoding = null;
    nativeBacked = false;
    loadedDocumentVersion = 0;
    currentDocumentVersion = 0;
    loadError = null;
    _notifyChanged();
  }

  bool updateCurrentText(String text) {
    if (currentText == text) {
      return false;
    }
    currentText = text;
    _notifyChanged();
    return true;
  }

  bool updateNativeDocumentVersion(int version) {
    if (!nativeBacked || currentDocumentVersion == version) {
      return false;
    }
    currentDocumentVersion = version;
    _notifyChanged();
    return true;
  }

  void _notifyChanged() {
    _onChanged?.call();
  }
}
