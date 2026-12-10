part of 'workspace_explorer_test.dart';

class _FakeWorkspaceFileService({
  final Completer<void>? createGate,
  final Completer<void>? stopGate,
}) extends WorkspaceFileService {
  final StreamController<String> _quickOpenRefreshController =
      StreamController<String>.broadcast(sync: true);
  final List<String> quickOpenFilterRefreshRequests = <String>[];
  final List<String> quickOpenRefreshRequests = <String>[];
  final List<bool> quickOpenRefreshAllowIncremental = <bool>[];
  Object? quickOpenSearchError;

  @override
  Stream<String> get quickOpenRefreshes => _quickOpenRefreshController.stream;

  void emitQuickOpenRefresh(String workspacePath) {
    _quickOpenRefreshController.add(workspacePath);
  }

  @override
  void scheduleQuickOpenFilterRefresh({required String workspacePath}) {
    quickOpenFilterRefreshRequests.add(workspacePath);
  }

  // Explorer widget tests must not start real background reindex timers or
  // native sessions. The fake exposes scheduling separately from completion.
  @override
  void scheduleQuickOpenRefresh({
    required String workspacePath,
    Duration debounce = const Duration(milliseconds: 500),
    bool allowIncremental = false,
  }) {
    quickOpenRefreshRequests.add(workspacePath);
    quickOpenRefreshAllowIncremental.add(allowIncremental);
  }

  StreamController<native.WorkspaceExplorerWatchBatch> _watchController =
      StreamController<native.WorkspaceExplorerWatchBatch>.broadcast();
  bool get hasExplorerWatchSubscriber => _watchController.hasListener;
  int explorerWatcherStarts = 0;
  int explorerWatcherStops = 0;
  Future<void> closeExplorerWatchStream() => _watchController.close();
  final Map<String, List<native.WorkspaceFileEntry>> childrenByDirectory =
      <String, List<native.WorkspaceFileEntry>>{};
  final Map<String, Map<String, List<native.WorkspaceFileEntry>>>
  childrenByWorkspacePath =
      <String, Map<String, List<native.WorkspaceFileEntry>>>{};
  final Map<String, List<native.WorkspaceFileEntry>>
  showAllChildrenByDirectory = <String, List<native.WorkspaceFileEntry>>{};
  final Map<String, Map<String, List<native.WorkspaceFileEntry>>>
  showAllChildrenByWorkspacePath =
      <String, Map<String, List<native.WorkspaceFileEntry>>>{};
  final Set<_ListChildrenCall> failingListChildrenCalls = <_ListChildrenCall>{};
  final List<String> createdFiles = <String>[];
  final List<String> copiedFiles = <String>[];
  final List<String> renamedFiles = <String>[];
  final List<String> deletedFiles = <String>[];
  final List<String> movedFiles = <String>[];
  void Function(String sourcePath, String movedPath)? beforeMoveEntry;
  final List<_SystemClipboardWrite> systemClipboardWrites =
      <_SystemClipboardWrite>[];
  final List<_ImportedClipboardCall> importedClipboardCalls =
      <_ImportedClipboardCall>[];
  final List<int> clearedClipboardSequences = <int>[];
  WorkspaceFileClipboardPayload? systemClipboard;
  int systemClipboardSequence = 0;
  final List<_ListChildrenCall> listChildrenCalls = <_ListChildrenCall>[];
  Future<void> Function(String workspacePath, String relativePath)?
  beforeListChildren;
  final List<bool> hideHiddenCalls = <bool>[];
  final List<List<String>> watchedPathUpdates = <List<String>>[];
  int projectionCalls = 0;
  final Map<String, String> writtenFiles = <String, String>{};
  final Map<String, DateTime> modifiedByPath = <String, DateTime>{};
  final List<String> modifiedLookupPaths = <String>[];

  @override
  Future<DateTime?> lastModifiedForFile({
    required String workspacePath,
    required String relativePath,
  }) async {
    modifiedLookupPaths.add(relativePath);
    return modifiedByPath[relativePath];
  }

  List<String> quickOpenEntries = <String>[];
  List<String> quickOpenDirectories = <String>[];
  final List<bool> quickOpenDirectoryModeRequests = <bool>[];

  void emitWatchBatch(
    List<String> directoryRelativePaths, {
    List<String> changedRelativePaths = const <String>[],
    List<String>? deferredQuickOpenPaths,
  }) {
    _watchController.add(
      native.WorkspaceExplorerWatchBatch(
        directoryRelativePaths: directoryRelativePaths,
        changedRelativePaths: changedRelativePaths,
        deferredQuickOpenPaths: deferredQuickOpenPaths,
        coalescedEventCount: 0,
      ),
    );
  }

  @override
  Future<List<native.WorkspaceQuickOpenMatch>> searchQuickOpenCached({
    required String workspacePath,
    required List<String> excludedDirectories,
    required String query,
    required bool includeGitignored,
    int limit = 50,
    bool includeDirectories = false,
  }) async {
    quickOpenDirectoryModeRequests.add(includeDirectories);
    if (quickOpenSearchError case final error?) {
      throw error;
    }
    final normalizedQuery = query.trim().toLowerCase();
    return <(String, bool)>[
          for (final path in quickOpenEntries) (path, false),
          if (includeDirectories)
            for (final path in quickOpenDirectories) (path, true),
        ]
        .where(
          (entry) =>
              normalizedQuery.isEmpty ||
              aleraFuzzyTextContains(entry.$1, normalizedQuery),
        )
        .take(limit)
        .map(
          (entry) => native.WorkspaceQuickOpenMatch(
            relativePath: entry.$1,
            score: 0,
            isDirectory: entry.$2,
          ),
        )
        .toList(growable: false);
  }

  @override
  Future<List<native.WorkspaceFileEntry>> listChildren({
    required String workspacePath,
    required String relativePath,
    required bool hideIgnored,
    bool hideHidden = false,
  }) async {
    final call = _ListChildrenCall(
      relativePath: relativePath,
      hideIgnored: hideIgnored,
    );
    listChildrenCalls.add(call);
    hideHiddenCalls.add(hideHidden);
    await beforeListChildren?.call(workspacePath, relativePath);
    if (failingListChildrenCalls.contains(call)) {
      throw StateError('Failed to list $relativePath');
    }
    final workspaceChildren = childrenByWorkspacePath[workspacePath];
    final workspaceShowAllChildren =
        showAllChildrenByWorkspacePath[workspacePath];
    final workspaceModeChildren = hideIgnored
        ? workspaceChildren
        : workspaceShowAllChildren;
    final entries =
        workspaceModeChildren?[relativePath] ??
        workspaceChildren?[relativePath] ??
        (hideIgnored
            ? childrenByDirectory[relativePath]
            : showAllChildrenByDirectory[relativePath]) ??
        childrenByDirectory[relativePath] ??
        const <native.WorkspaceFileEntry>[];
    if (!hideHidden) {
      return entries;
    }
    return entries.where((entry) => !entry.isHidden).toList(growable: false);
  }

  @override
  Future<native.WorkspaceExplorerTreeProjection> projectExplorerTree({
    required String workspaceName,
    required String workspacePath,
    required List<native.WorkspaceExplorerDirectoryChildren> directories,
    native.WorkspaceExplorerDirectoryChildren? replacement,
  }) async {
    projectionCalls += 1;
    return _projectExplorerTree(
      workspaceName: workspaceName,
      workspacePath: workspacePath,
      directories: directories,
      replacement: replacement,
    );
  }

  int nativeProjectionStarts = 0;
  int nativeProjectionUpdates = 0;
  int nativeProjectionStops = 0;
  bool failNextNativeProjection = false;
  Completer<void>? nextProjectionUpdateGate;
  BigInt _nextProjectionId = BigInt.one;
  final Map<BigInt, _FakeExplorerNativeProjection> _nativeProjections = {};

  @override
  Future<native.WorkspaceExplorerProjectionHandle>
  startExplorerProjectionSession({
    required String workspaceName,
    required String workspacePath,
    required List<native.WorkspaceExplorerDirectoryChildren> directories,
  }) async {
    nativeProjectionStarts++;
    final id = _nextProjectionId;
    _nextProjectionId += BigInt.one;
    _nativeProjections[id] = _FakeExplorerNativeProjection(
      name: workspaceName,
      path: workspacePath,
      version: BigInt.zero,
      projection: _projectExplorerTree(
        workspaceName: workspaceName,
        workspacePath: workspacePath,
        directories: directories,
      ),
    );
    return native.WorkspaceExplorerProjectionHandle(
      id: id,
      version: BigInt.zero,
    );
  }

  @override
  Future<native.WorkspaceExplorerProjectionDelta>
  updateExplorerProjectionSession({
    required native.WorkspaceExplorerProjectionHandle handle,
    required native.WorkspaceExplorerDirectoryChildren replacement,
  }) async {
    nativeProjectionUpdates++;
    final gate = nextProjectionUpdateGate;
    nextProjectionUpdateGate = null;
    await gate?.future;
    if (failNextNativeProjection) {
      failNextNativeProjection = false;
      throw StateError('synthetic stale native Explorer session');
    }
    final session = _nativeProjections[handle.id];
    if (session == null || session.version != handle.version) {
      throw StateError('stale native Explorer projection');
    }
    final before = session.projection;
    final after = _projectExplorerTree(
      workspaceName: session.name,
      workspacePath: session.path,
      directories: before.directories,
      replacement: replacement,
    );
    final priorDirs = {
      for (final item in before.directories) item.relativePath: item,
    };
    final afterDirs = {
      for (final item in after.directories) item.relativePath: item,
    };
    final priorNodes = {for (final item in before.nodes) item.id: item};
    final afterNodes = {for (final item in after.nodes) item.id: item};
    final priorBindings = {
      for (final item in before.entryBindings) item.nodeId: item,
    };
    final afterBindings = {
      for (final item in after.entryBindings) item.nodeId: item,
    };
    final version = session.version + BigInt.one;
    session
      ..version = version
      ..projection = after;
    return native.WorkspaceExplorerProjectionDelta(
      version: version,
      changedDirectories: [
        for (final item in after.directories)
          if (!workspaceExplorerDirectoryChildrenUnchanged(
            priorDirs[item.relativePath]?.children,
            item.children,
          ))
            item,
      ],
      removedDirectoryPaths: [
        for (final path in priorDirs.keys)
          if (!afterDirs.containsKey(path)) path,
      ],
      changedNodes: [
        for (final item in after.nodes)
          if (!_fakeExplorerNodeEqual(priorNodes[item.id], item) ||
              (before.directories.isEmpty &&
                  after.directories.isNotEmpty &&
                  item.id == 'workspace-root'))
            item,
      ],
      removedNodeIds: [
        for (final id in priorNodes.keys)
          if (!afterNodes.containsKey(id)) id,
      ],
      changedBindings: [
        for (final item in after.entryBindings)
          if (priorBindings[item.nodeId]?.relativePath != item.relativePath)
            item,
      ],
      removedBindingNodeIds: [
        for (final id in priorBindings.keys)
          if (!afterBindings.containsKey(id)) id,
      ],
    );
  }

  @override
  Future<void> stopExplorerProjectionSession({
    required native.WorkspaceExplorerProjectionHandle handle,
  }) async {
    nativeProjectionStops++;
    _nativeProjections.remove(handle.id);
  }

  @override
  Future<native.WorkspaceExplorerWatcherHandle> startExplorerWatcher({
    required String workspacePath,
  }) async {
    explorerWatcherStarts++;
    if (_watchController.isClosed) {
      _watchController =
          StreamController<native.WorkspaceExplorerWatchBatch>.broadcast();
    }
    return const native.WorkspaceExplorerWatcherHandle(id: 'watcher-1');
  }

  @override
  Future<void> updateExplorerWatcher({
    required native.WorkspaceExplorerWatcherHandle handle,
    required List<String> watchedRelativePaths,
  }) async {
    watchedPathUpdates.add(watchedRelativePaths);
  }

  @override
  Stream<native.WorkspaceExplorerWatchBatch> watchExplorerEvents({
    required native.WorkspaceExplorerWatcherHandle handle,
  }) {
    return _watchController.stream;
  }

  @override
  Future<void> stopExplorerWatcher({
    required native.WorkspaceExplorerWatcherHandle handle,
  }) async {
    explorerWatcherStops++;
    await stopGate?.future;
  }

  @override
  Future<native.WorkspaceFileEntry> createFile({
    required String workspacePath,
    required String parentRelativePath,
    required String name,
  }) async {
    createdFiles.add(name);
    await createGate?.future;
    final relativePath = parentRelativePath.isEmpty
        ? name
        : '$parentRelativePath/$name';
    final entry = _file(relativePath);
    childrenByDirectory[parentRelativePath] = <native.WorkspaceFileEntry>[
      ...?childrenByDirectory[parentRelativePath],
      entry,
    ];
    return entry;
  }

  @override
  Future<native.WorkspaceEditorTextFile> writeEditorTextFile({
    required String workspacePath,
    required String relativePath,
    required String currentDisplayContent,
    required String? originalRawContent,
    required String? originalDisplayContent,
    required String? expectedContentToken,
    required bool overwriteIfChanged,
    required int tabSize,
    required native.WorkspaceTextEncoding encoding,
  }) async {
    writtenFiles[relativePath] = currentDisplayContent;
    return native.WorkspaceEditorTextFile(
      rawContent: currentDisplayContent,
      displayContent: currentDisplayContent,
      contentToken: '$relativePath-saved-token',
      modifiedMillis: 1,
      size: .from(currentDisplayContent.length),
      encoding: encoding,
    );
  }

  @override
  Future<native.WorkspaceFileEntry> copyEntry({
    required String workspacePath,
    required String relativePath,
    required String targetParentRelativePath,
  }) async {
    copiedFiles.add('$relativePath->$targetParentRelativePath');
    final copyName = '${relativePath.split('/').last} copy';
    final copyPath = targetParentRelativePath.isEmpty
        ? copyName
        : '$targetParentRelativePath/$copyName';
    final entry = _file(copyPath);
    childrenByDirectory[targetParentRelativePath] = <native.WorkspaceFileEntry>[
      ...?childrenByDirectory[targetParentRelativePath],
      entry,
    ];
    return entry;
  }

  @override
  Future<native.WorkspaceFileEntry> renameEntry({
    required String workspacePath,
    required String relativePath,
    required String newName,
  }) async {
    renamedFiles.add('$relativePath->$newName');
    final parent = relativePath.contains('/')
        ? relativePath.substring(0, relativePath.lastIndexOf('/'))
        : '';
    return _file(parent.isEmpty ? newName : '$parent/$newName');
  }

  @override
  Future<void> deleteEntry({
    required String workspacePath,
    required String relativePath,
    bool useTrash = true,
  }) async {
    deletedFiles.add(relativePath);
  }

  @override
  Future<native.WorkspaceFileEntry> moveEntry({
    required String workspacePath,
    required String relativePath,
    required String targetParentRelativePath,
  }) async {
    final name = relativePath.split('/').last;
    final movedPath = targetParentRelativePath.isEmpty
        ? name
        : '$targetParentRelativePath/$name';
    beforeMoveEntry?.call(relativePath, movedPath);
    movedFiles.add('$relativePath->$targetParentRelativePath');
    return _file(movedPath);
  }

  @override
  Future<int?> writeSystemFileClipboard({
    required List<String> paths,
    required WorkspaceFileClipboardOperation operation,
  }) async {
    systemClipboardSequence += 1;
    systemClipboard = WorkspaceFileClipboardPayload(
      paths: List<String>.unmodifiable(paths),
      operation: operation,
      sequenceNumber: systemClipboardSequence,
    );
    systemClipboardWrites.add(
      _SystemClipboardWrite(
        paths: List<String>.unmodifiable(paths),
        operation: operation,
      ),
    );
    return systemClipboardSequence;
  }

  @override
  Future<WorkspaceFileClipboardPayload?> readSystemFileClipboard() async =>
      systemClipboard;

  @override
  Future<int?> systemFileClipboardSequenceNumber() async =>
      systemClipboardSequence;

  @override
  Future<bool> clearSystemFileClipboardIfSequence(int sequenceNumber) async {
    if (sequenceNumber != systemClipboardSequence) {
      return false;
    }
    clearedClipboardSequences.add(sequenceNumber);
    systemClipboard = null;
    systemClipboardSequence += 1;
    return true;
  }

  @override
  Future<List<native.WorkspaceFileEntry>> importEntries({
    required String workspacePath,
    required List<String> sourcePaths,
    required String targetParentRelativePath,
    required bool moveSources,
  }) async {
    importedClipboardCalls.add(
      _ImportedClipboardCall(
        sourcePaths: List<String>.unmodifiable(sourcePaths),
        targetParentRelativePath: targetParentRelativePath,
        moveSources: moveSources,
      ),
    );
    return <native.WorkspaceFileEntry>[
      for (final sourcePath in sourcePaths)
        _file(
          targetParentRelativePath.isEmpty
              ? p.basename(sourcePath)
              : '$targetParentRelativePath/${p.basename(sourcePath)}',
        ),
    ];
  }
}

final class _FakeExplorerNativeProjection {
  _FakeExplorerNativeProjection({
    required this.name,
    required this.path,
    required this.version,
    required this.projection,
  });

  final String name;
  final String path;
  BigInt version;
  native.WorkspaceExplorerTreeProjection projection;
}

bool _fakeExplorerNodeEqual(
  native.WorkspaceExplorerTreeNode? before,
  native.WorkspaceExplorerTreeNode after,
) =>
    before != null &&
    before.id == after.id &&
    before.name == after.name &&
    before.kind == after.kind &&
    before.parentId == after.parentId &&
    before.virtualPath == after.virtualPath &&
    before.sourcePath == after.sourcePath &&
    before.entryId == after.entryId &&
    listEquals(before.childIds, after.childIds) &&
    before.isExpanded == after.isExpanded &&
    before.isVirtual == after.isVirtual;

class const _SystemClipboardWrite({
  required final List<String> paths,
  required final WorkspaceFileClipboardOperation operation,
});

class const _ImportedClipboardCall({
  required final List<String> sourcePaths,
  required final String targetParentRelativePath,
  required final bool moveSources,
});

class const _ListChildrenCall({
  required final String relativePath,
  required final bool hideIgnored,
}) {
  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is _ListChildrenCall &&
          other.relativePath == relativePath &&
          other.hideIgnored == hideIgnored;

  @override
  int get hashCode => Object.hash(relativePath, hideIgnored);
}

native.WorkspaceExplorerTreeProjection _projectExplorerTree({
  required String workspaceName,
  required String workspacePath,
  required List<native.WorkspaceExplorerDirectoryChildren> directories,
  native.WorkspaceExplorerDirectoryChildren? replacement,
}) {
  final directoriesByPath = <String, List<native.WorkspaceFileEntry>>{
    for (final directory in directories)
      directory.relativePath: directory.children,
  };
  if (replacement != null) {
    final previous = directoriesByPath[replacement.relativePath];
    if (previous != null) {
      final nextPaths = replacement.children
          .map((entry) => entry.relativePath)
          .toSet();
      for (final entry in previous) {
        if (!nextPaths.contains(entry.relativePath)) {
          _removeProjectedSubtree(directoriesByPath, entry.relativePath);
        }
      }
    }
    directoriesByPath[replacement.relativePath] = replacement.children;
  }
  final knownPaths = directoriesByPath.values
      .expand((children) => children.map((entry) => entry.relativePath))
      .toSet();
  directoriesByPath.removeWhere(
    (path, _) => path.isNotEmpty && !knownPaths.contains(path),
  );

  final nodes = <String, native.WorkspaceExplorerTreeNode>{
    'workspace-root': native.WorkspaceExplorerTreeNode(
      id: 'workspace-root',
      name: workspaceName,
      kind: native.WorkspaceExplorerTreeNodeKind.root,
      parentId: '',
      virtualPath: '/',
      sourcePath: workspacePath,
      childIds: <String>[],
      isExpanded: true,
      isVirtual: false,
    ),
  };
  final entryBindings = <native.WorkspaceExplorerEntryBinding>[];
  for (final entries in directoriesByPath.values) {
    for (final entry in entries) {
      _addProjectedEntry(nodes, entryBindings, entry);
      if (entry.kind == native.WorkspaceFileKind.directory &&
          entry.hasChildrenHint &&
          !directoriesByPath.containsKey(entry.relativePath)) {
        _addProjectedPlaceholder(nodes, entry.relativePath);
      }
    }
  }

  return native.WorkspaceExplorerTreeProjection(
    directories: directoriesByPath.entries
        .map(
          (entry) => native.WorkspaceExplorerDirectoryChildren(
            relativePath: entry.key,
            children: entry.value,
          ),
        )
        .toList(growable: false),
    nodes: nodes.values.toList(growable: false),
    entryBindings: entryBindings,
  );
}

void _removeProjectedSubtree(
  Map<String, List<native.WorkspaceFileEntry>> directoriesByPath,
  String relativePath,
) {
  final prefix = '$relativePath/';
  directoriesByPath.removeWhere(
    (path, _) => path == relativePath || path.startsWith(prefix),
  );
  for (final entry in directoriesByPath.entries.toList()) {
    directoriesByPath[entry.key] = entry.value
        .where(
          (child) =>
              child.relativePath != relativePath &&
              !child.relativePath.startsWith(prefix),
        )
        .toList(growable: false);
  }
}

void _addProjectedEntry(
  Map<String, native.WorkspaceExplorerTreeNode> nodes,
  List<native.WorkspaceExplorerEntryBinding> entryBindings,
  native.WorkspaceFileEntry entry,
) {
  final parts = entry.relativePath.split('/');
  var parentId = 'workspace-root';
  var currentPath = '';
  for (var index = 0; index < parts.length; index += 1) {
    final part = parts[index];
    currentPath = currentPath.isEmpty ? part : '$currentPath/$part';
    final isLeaf = index == parts.length - 1;
    final nodeId = 'path:$currentPath';
    if (!nodes.containsKey(nodeId)) {
      nodes[nodeId] = native.WorkspaceExplorerTreeNode(
        id: nodeId,
        name: part,
        kind: isLeaf && entry.kind != native.WorkspaceFileKind.directory
            ? native.WorkspaceExplorerTreeNodeKind.file
            : native.WorkspaceExplorerTreeNodeKind.folder,
        parentId: parentId,
        virtualPath: '/$currentPath',
        sourcePath: currentPath,
        entryId: isLeaf ? entry.relativePath : null,
        childIds: <String>[],
        isExpanded: false,
        isVirtual: false,
      );
      _appendProjectedChild(nodes, parentId, nodeId);
    }
    if (isLeaf) {
      entryBindings.add(
        native.WorkspaceExplorerEntryBinding(
          nodeId: nodeId,
          relativePath: entry.relativePath,
        ),
      );
    }
    parentId = nodeId;
  }
}

void _addProjectedPlaceholder(
  Map<String, native.WorkspaceExplorerTreeNode> nodes,
  String parentPath,
) {
  final parentId = 'path:$parentPath';
  final nodeId = '__alera_placeholder__:$parentPath';
  if (!nodes.containsKey(parentId) || nodes.containsKey(nodeId)) {
    return;
  }
  nodes[nodeId] = native.WorkspaceExplorerTreeNode(
    id: nodeId,
    name: '',
    kind: native.WorkspaceExplorerTreeNodeKind.file,
    parentId: parentId,
    virtualPath: '/$parentPath/.alera-placeholder',
    sourcePath: '',
    childIds: <String>[],
    isExpanded: false,
    isVirtual: true,
  );
  _appendProjectedChild(nodes, parentId, nodeId);
}

void _appendProjectedChild(
  Map<String, native.WorkspaceExplorerTreeNode> nodes,
  String parentId,
  String childId,
) {
  final parent = nodes[parentId];
  if (parent != null && !parent.childIds.contains(childId)) {
    parent.childIds.add(childId);
  }
}
