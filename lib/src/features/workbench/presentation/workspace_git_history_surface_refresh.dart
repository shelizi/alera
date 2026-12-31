part of 'workspace_git_history_surface.dart';

extension _WorkspaceGitHistoryRefresh on _WorkspaceGitHistorySurfaceState {
  /// Reads the history again while the rows stay on screen, so the reading
  /// position and the chosen commit survive a refresh.
  Future<void> _refreshInPlace() async {
    if (_viewModels.isEmpty || _error != null) return _initializeHistory();
    final generation = ++_generation;
    final path = _sourceControlScope.path;
    bool isCurrent() =>
        mounted &&
        generation == _generation &&
        path == _sourceControlScope.path;
    _headAutofocusPending = false;
    _setSurfaceState(() {
      _loading = true;
      _loadingMore = false;
      _pageFailed = false;
    });
    try {
      // A perspective chosen meanwhile waits for this same discovery.
      final discovery = _loadBranchPerspectives();
      _branchDiscovery = discovery;
      await discovery;
      if (identical(_branchDiscovery, discovery)) _branchDiscovery = null;
      if (!isCurrent()) return;
      await _refreshMergedBranchState();
      if (!isCurrent()) return;
      final result = await ref
          .read(gitBackendProvider)
          .history(
            path,
            // As far back as was read, or the place would be lost.
            limit: math.max(WorkspaceGitHistorySurface.pageSize, _items.length),
            baseRef: _allBranches ? null : _selectedRef,
            includeAllRefs: _allBranches,
            includedRefs: _includedRefs,
            filePath: widget.tab.gitHistoryFilePath,
          );
      if (!isCurrent()) return;
      final top = _topRow();
      _setSurfaceState(() {
        _applyFirstPage(result);
        if (!_items.any((item) => item.id == _compareAnchorId)) {
          _compareAnchorId = null;
        }
      });
      _keepTopRow(top);
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (isCurrent()) _onScroll();
      });
    } catch (error) {
      if (!isCurrent()) return;
      _setSurfaceState(() => _loading = false);
      AleraToast.show(
        context,
        message: context.tr(error.toString()),
        tone: .error,
      );
    }
  }

  /// The first commit in view, unless the list is at its start, where new
  /// commits are meant to show.
  ({String id, double past})? _topRow() {
    if (!_verticalController.hasClients) return null;
    const height = GitHistoryGraphPainter.laneHeight;
    final pixels = _verticalController.position.pixels;
    final index = pixels ~/ height;
    if (pixels <= 0 || index >= _viewModels.length) return null;
    return (
      id: _viewModels[index].historyItem.id,
      past: pixels - index * height,
    );
  }

  void _keepTopRow(({String id, double past})? top) {
    if (top == null || !_verticalController.hasClients) return;
    final index = _viewModels.indexWhere((row) => row.historyItem.id == top.id);
    if (index < 0) return;
    const height = GitHistoryGraphPainter.laneHeight;
    final position = _verticalController.position;
    final end = math.max(
      0.0,
      _viewModels.length * height - position.viewportDimension,
    );
    // Before the next frame, so the rows are never seen moved.
    _verticalController.jumpTo(math.min(index * height + top.past, end));
  }
}
