part of 'workspace_tabs_screen.dart';

bool _validDiffPath(Object? value) =>
    value is String &&
    value.isNotEmpty &&
    value.length <= 4096 &&
    !value.contains('\\') &&
    !value.contains(':') &&
    !value.contains('\u0000') &&
    !value
        .split('/')
        .any(
          (part) =>
              part.isEmpty ||
              part == '.' ||
              part == '..' ||
              const {'.git', '.hg', '.svn'}.contains(part.toLowerCase()),
        );

bool _validDiffOid(Object? value) =>
    value is String && RegExp(r'^[0-9a-f]{40}$').hasMatch(value);

class _DesktopGitDiffTab extends ConsumerWidget {
  const _DesktopGitDiffTab({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.tab,
    required this.editTargetBlocked,
  });

  final String hostId;
  final String workspaceId;
  final WorkspaceTabSummary tab;
  final bool Function(String path) editTargetBlocked;

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final payload = tab.payload;
    final root = payload['gitDiffRoot'];
    final source = payload['gitDiffSource'] ?? 'workingTree';
    final scope = payload['gitDiffScope'];
    final path = payload['filePath'];
    final oldPath = payload['gitDiffOldPath'];
    if (root != null && root != '' && root != '.') {
      return const _DiffTabMessage(
        'Nested repository diffs are not supported on mobile yet.',
      );
    }
    if (!const {'all', 'file', 'fileAll'}.contains(scope) ||
        (scope != 'all' && !_validDiffPath(path)) ||
        (scope == 'all' && path != null)) {
      return const _DiffTabMessage(
        'Invalid desktop Git diff scope or file path.',
      );
    }
    if (source == 'workingTree') {
      final area = payload['gitDiffArea'];
      final selectedArea = MobileGitDiffArea.values
          .where((item) => item.name == area)
          .firstOrNull;
      if ((scope == 'file' && selectedArea == null) ||
          (scope != 'file' && area != null)) {
        return const _DiffTabMessage('Invalid desktop Git change area.');
      }
      final connection = ref.watch(hostConnectionControllerProvider(hostId));
      final client = connection.asData?.value;
      if (client == null) {
        return connection.hasError
            ? _DiffTabMessage(
                'Could not connect to Host: {error}',
                values: {'error': connection.error},
              )
            : const Center(child: CircularProgressIndicator());
      }
      if (!client.supportsWorkspaceGitDiffArea) {
        return const _DiffTabMessage(
          'Update the Host for staged, unstaged and untracked diffs.',
        );
      }
      return _DesktopWorkingTreeDiff(
        key: ValueKey((
          client,
          hostId,
          workspaceId,
          tab.id,
          path,
          selectedArea,
        )),
        client: client,
        hostId: hostId,
        workspaceId: workspaceId,
        tabId: tab.id,
        path: path as String?,
        area: selectedArea,
        editTargetBlocked: editTargetBlocked,
      );
    }
    if (source == 'pullRequest') {
      final selection = MobileRetainedReviewDiffSelection.fromTab(
        workspaceId: workspaceId,
        tabId: tab.id,
        payload: payload,
      );
      if (selection == null || tab.workspaceId != workspaceId) {
        return const _DiffTabMessage('Invalid saved pull request comparison.');
      }
      final connection = ref.watch(hostConnectionControllerProvider(hostId));
      final client = connection.asData?.value;
      if (connection.isLoading || client == null) {
        return connection.hasError
            ? const _DiffTabMessage('Could not connect to Host.')
            : const Center(child: CircularProgressIndicator());
      }
      if (!client.supportsWorkspaceGitRetainedReviewDiff) {
        return const _DiffTabMessage(
          'Update the paired Host to view saved pull request diffs.',
        );
      }
      return _DesktopCommitDiff(
        key: ValueKey((client, selection.identity)),
        hostId: hostId,
        workspaceId: workspaceId,
        base: selection.baseCommit,
        target: selection.targetCommit,
        path: null,
        includeBranches: false,
        retainedReview: selection,
      );
    }
    if (source != 'commit' && source != 'branchCompare') {
      return const _DiffTabMessage(
        'This desktop revision or hosted review diff is not supported on mobile yet.',
      );
    }
    if (oldPath != null && oldPath != path) {
      return const _DiffTabMessage(
        'Renamed-file history needs both original and destination paths. Open the comparison on desktop.',
      );
    }
    final target = payload['gitDiffCommitOid'];
    final base = payload['gitDiffParentOid'];
    if (!_validDiffOid(target) ||
        (base != null && !_validDiffOid(base)) ||
        (source == 'branchCompare' &&
            (scope != 'all' ||
                base == null ||
                payload['gitBranchCompareMode'] != 'mergeBase'))) {
      return const _DiffTabMessage(
        'Invalid saved commit or merge-base comparison.',
      );
    }
    final connection = ref.watch(hostConnectionControllerProvider(hostId));
    final client = connection.value;
    if (client == null) {
      if (connection.hasError) {
        return _DiffTabMessage(
          'Could not connect to Host: {error}',
          values: {'error': connection.error},
        );
      }
      return const Center(child: CircularProgressIndicator());
    }
    if (!client.supportsWorkspaceGitCompare ||
        (source == 'branchCompare' &&
            !client.supportsWorkspaceGitBranchHistory)) {
      return const _DiffTabMessage(
        'Update the paired Host to view this Git comparison.',
      );
    }
    return _DesktopCommitDiff(
      key: ValueKey(client),
      hostId: hostId,
      workspaceId: workspaceId,
      base: base as String?,
      target: target as String,
      path: path as String?,
      includeBranches: client.supportsWorkspaceGitBranchHistory,
    );
  }
}

class _DiffTabMessage extends StatelessWidget {
  const _DiffTabMessage(this.message, {this.onRetry, this.values = const {}});

  final String message;
  final VoidCallback? onRetry;
  final Map<String, Object?> values;

  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: AleraTokens.contentPadding,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          MobileText(message, values: values, textAlign: TextAlign.center),
          if (onRetry != null)
            TextButton.icon(
              icon: const Icon(Icons.refresh),
              label: const MobileText('Retry'),
              onPressed: onRetry,
            ),
        ],
      ),
    ),
  );
}

/// A desktop all-files comparison opens the first exact patch immediately.
/// The patch screen already supplies a searchable picker and next/previous.
class _DesktopCommitDiff extends ConsumerStatefulWidget {
  const _DesktopCommitDiff({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.base,
    required this.target,
    required this.path,
    required this.includeBranches,
    this.retainedReview,
  });

  final String hostId;
  final String workspaceId;
  final String? base;
  final String target;
  final String? path;
  final bool includeBranches;
  final MobileRetainedReviewDiffSelection? retainedReview;

  @override
  ConsumerState<_DesktopCommitDiff> createState() => _DesktopCommitDiffState();
}

class _DesktopCommitDiffState extends ConsumerState<_DesktopCommitDiff> {
  late Future<MobileWorkspaceGitComparison>? _comparison;

  @override
  void initState() {
    super.initState();
    _comparison = widget.path == null ? _fetch() : null;
  }

  Future<MobileWorkspaceGitComparison> _fetch() {
    final pending = _readComparison();
    pending.ignore();
    return pending;
  }

  Future<MobileWorkspaceGitComparison> _readComparison() async {
    final client = await ref.read(
      hostConnectionControllerProvider(widget.hostId).future,
    );
    final retained = widget.retainedReview;
    final result = retained != null
        ? await client.compareRetainedReviewDiff(retained)
        : widget.includeBranches
        ? await client.compareWorkspaceGitBranchCommits(
            workspaceId: widget.workspaceId,
            baseCommit: widget.base,
            targetCommit: widget.target,
          )
        : await client.compareWorkspaceGitCommits(
            workspaceId: widget.workspaceId,
            baseCommit: widget.base,
            targetCommit: widget.target,
          );
    if (!mounted ||
        !identical(
          ref
              .read(hostConnectionControllerProvider(widget.hostId))
              .asData
              ?.value,
          client,
        ) ||
        result.baseCommit != widget.base ||
        result.targetCommit != widget.target ||
        result.includeBranches != widget.includeBranches ||
        result.items.any((file) => !_validDiffPath(file.relativePath))) {
      throw StateError(
        'Git comparison does not match the saved desktop snapshot.',
      );
    }
    return result;
  }

  Widget _patch(
    String path, {
    List<MobileWorkspaceGitChangedFile> files = const [],
    bool truncated = false,
  }) => WorkspaceGitRevisionPatchScreen(
    hostId: widget.hostId,
    workspaceId: widget.workspaceId,
    baseCommit: widget.base,
    targetCommit: widget.target,
    relativePath: path,
    includeBranches: widget.includeBranches,
    retainedReview: widget.retainedReview,
    changedFiles: files,
    changedFilesTruncated: truncated,
    embedded: true,
  );

  @override
  Widget build(BuildContext context) {
    if (widget.path case final String path) return _patch(path);
    return FutureBuilder(
      future: _comparison,
      builder: (context, snapshot) {
        if (snapshot.connectionState != ConnectionState.done) {
          return const Center(child: CircularProgressIndicator());
        }
        if (snapshot.hasError) {
          return _DiffTabMessage(
            'Cannot compare commits: {error}',
            values: {'error': snapshot.error},
            onRetry: () => setState(() => _comparison = _fetch()),
          );
        }
        final comparison = snapshot.requireData;
        if (comparison.items.isEmpty) {
          return _DiffTabMessage(
            comparison.truncated
                ? 'No changed files in the loaded comparison.'
                : 'No file changes between commits',
            onRetry: () => setState(() => _comparison = _fetch()),
          );
        }
        return _patch(
          comparison.items.first.relativePath,
          files: comparison.items,
          truncated: comparison.truncated,
        );
      },
    );
  }
}

typedef _DiffAreaFile = ({String path, MobileGitDiffArea area});
typedef _DiffAreaCatalog = ({List<_DiffAreaFile> files, bool truncated});
typedef _DiffCatalogReceipt = ({_DiffAreaCatalog catalog, int epoch});

class _DesktopWorkingTreeDiff extends ConsumerStatefulWidget {
  const _DesktopWorkingTreeDiff({
    super.key,
    required this.client,
    required this.hostId,
    required this.workspaceId,
    required this.tabId,
    required this.path,
    required this.area,
    required this.editTargetBlocked,
  });

  final MobileRuntimeClient client;
  final String hostId;
  final String workspaceId;
  final String tabId;
  final String? path;
  final MobileGitDiffArea? area;
  final bool Function(String path) editTargetBlocked;

  @override
  ConsumerState<_DesktopWorkingTreeDiff> createState() =>
      _DesktopWorkingTreeDiffState();
}

class _DesktopWorkingTreeDiffState
    extends ConsumerState<_DesktopWorkingTreeDiff> {
  late final _cache = ref.read(mobileGitReadCacheProvider);
  late Future<_DiffCatalogReceipt> _catalog;
  _DiffCatalogReceipt? _initial;
  int _epoch = 0;

  MobileGitReadKey get _statusKey => (
    host: widget.hostId,
    workspace: widget.workspaceId,
    view: 'status',
    perspective: null,
  );

  @override
  void initState() {
    super.initState();
    final saved = widget.path == null
        ? _cache.peek<MobileWorkspaceGitStatus>(_statusKey, widget.client)
        : null;
    final catalog = widget.path != null
        ? _fixedCatalog()
        : saved == null
        ? null
        : _fromStatus(saved);
    if (catalog != null) _initial = (catalog: catalog, epoch: 0);
    _catalog = _fetchCatalog(initial: true);
  }

  _DiffAreaCatalog _fixedCatalog() {
    final path = widget.path!;
    final area = widget.area;
    return (
      files: [
        if (area != null)
          (path: path, area: area)
        else
          for (final area in MobileGitDiffArea.values) (path: path, area: area),
      ],
      truncated: false,
    );
  }

  void _refresh() {
    setState(() {
      _epoch++;
      _catalog = _fetchCatalog(initial: false);
    });
  }

  Future<_DiffCatalogReceipt> _fetchCatalog({required bool initial}) async {
    final client = widget.client;
    final epoch = _epoch;
    if (!client.supportsWorkspaceGitDiffArea) {
      throw UnsupportedError(
        'Update the Host for staged, unstaged and untracked diffs.',
      );
    }
    if (widget.path != null) return (catalog: _fixedCatalog(), epoch: epoch);
    if (!client.supportsWorkspaceGitStatus) {
      throw UnsupportedError('Update the Host for the changed file list.');
    }
    final workspace = widget.workspaceId;
    final status = await _cache.load<MobileWorkspaceGitStatus>(
      _statusKey,
      client,
      () => client.loadWorkspaceGitStatus(workspace, initial: initial),
      joinInitial: initial,
      discardOnError: true,
    );
    return (catalog: _fromStatus(status), epoch: epoch);
  }

  static _DiffAreaCatalog _fromStatus(MobileWorkspaceGitStatus status) {
    final files = <_DiffAreaFile>{
      for (final entry in status.items)
        if (_validDiffPath(entry.relativePath)) ...[
          if (entry.untracked)
            (path: entry.relativePath, area: MobileGitDiffArea.untracked),
          if (entry.unstaged && !entry.untracked)
            (path: entry.relativePath, area: MobileGitDiffArea.unstaged),
          if (entry.staged)
            (path: entry.relativePath, area: MobileGitDiffArea.staged),
        ],
    }.toList();
    return (
      files: files,
      truncated:
          status.truncated ||
          status.items.any((entry) => !_validDiffPath(entry.relativePath)),
    );
  }

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: _catalog,
    initialData: _initial,
    builder: (context, snapshot) {
      final waiting = snapshot.connectionState != ConnectionState.done;
      if (!waiting && snapshot.hasError) {
        return _DiffTabMessage(
          'Could not open working-tree diff: {error}',
          values: {'error': snapshot.error},
          onRetry: _refresh,
        );
      }
      final receipt = snapshot.data;
      if (receipt == null || (waiting && receipt.catalog.files.isEmpty)) {
        return const Center(child: CircularProgressIndicator());
      }
      final catalog = receipt.catalog;
      if (catalog.files.isEmpty) {
        return _DiffTabMessage(
          catalog.truncated
              ? 'No displayable changed files.'
              : 'No working-tree changes',
          onRetry: _refresh,
        );
      }
      return _WorkingTreeAreaPatch(
        client: widget.client,
        reviewAllFiles: widget.path == null,
        hostId: widget.hostId,
        workspaceId: widget.workspaceId,
        selectionKey: (
          host: widget.hostId,
          workspace: widget.workspaceId,
          view: 'workingTreeSelection',
          perspective: (widget.tabId, widget.path, widget.area),
        ),
        catalog: catalog,
        catalogUpdating: waiting,
        refreshEpoch: receipt.epoch,
        refreshCatalog: _refresh,
        editTargetBlocked: widget.editTargetBlocked,
      );
    },
  );
}

class _WorkingTreeAreaPatch extends ConsumerStatefulWidget {
  const _WorkingTreeAreaPatch({
    required this.client,
    required this.hostId,
    required this.workspaceId,
    required this.selectionKey,
    required this.catalog,
    required this.catalogUpdating,
    required this.refreshEpoch,
    required this.refreshCatalog,
    required this.reviewAllFiles,
    required this.editTargetBlocked,
  });

  final String hostId;
  final String workspaceId;
  final MobileRuntimeClient client;
  final MobileGitReadKey selectionKey;
  final _DiffAreaCatalog catalog;
  final bool catalogUpdating;
  final int refreshEpoch;
  final VoidCallback refreshCatalog;
  final bool reviewAllFiles;
  final bool Function(String path) editTargetBlocked;

  @override
  ConsumerState<_WorkingTreeAreaPatch> createState() =>
      _WorkingTreeAreaPatchState();
}

class _WorkingTreeAreaPatchState extends ConsumerState<_WorkingTreeAreaPatch> {
  late final _cache = ref.read(mobileGitReadCacheProvider);
  int _index = 0;
  bool _fullContext = false;
  _DiffAreaFile get _file => widget.catalog.files[_index];

  @override
  void initState() {
    super.initState();
    final saved = _cache.peek<MobileGitDiffVisit>(
      widget.selectionKey,
      widget.client,
    );
    if (saved == null) return;
    final index = widget.catalog.files.indexOf((
      path: saved.path,
      area: saved.area,
    ));
    if (index >= 0) {
      _index = index;
      _fullContext =
          saved.fullContext && widget.client.supportsWorkspaceGitFullContext;
    }
  }

  void _rememberSelection() {
    _cache.remember(widget.selectionKey, widget.client, (
      path: _file.path,
      area: _file.area,
      fullContext: _fullContext,
    ));
  }

  @override
  void didUpdateWidget(covariant _WorkingTreeAreaPatch oldWidget) {
    super.didUpdateWidget(oldWidget);
    final selected = oldWidget.catalog.files[_index];
    final index = widget.catalog.files.indexOf(selected);
    _index = index >= 0 ? index : 0;
    if (!widget.catalogUpdating && index < 0) _rememberSelection();
  }

  void _select(int index) {
    if (index < 0 || index >= widget.catalog.files.length || index == _index) {
      return;
    }
    setState(() {
      _index = index;
      _rememberSelection();
    });
  }

  Future<void> _chooseFile() async {
    final files = widget.catalog.files;
    final selected = await showModalBottomSheet<int>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      builder: (_) => _DiffAreaPicker(files: files, selected: _index),
    );
    if (mounted &&
        selected != null &&
        selected >= 0 &&
        selected < files.length) {
      _select(widget.catalog.files.indexOf(files[selected]));
    }
  }

  @override
  Widget build(BuildContext context) => Column(
    children: [
      LayoutBuilder(
        builder: (context, constraints) {
          final navigation = <Widget>[
            IconButton(
              tooltip: mobileText(context, 'Previous changed area'),
              icon: const Icon(Icons.chevron_left),
              onPressed: _index > 0 ? () => _select(_index - 1) : null,
            ),
            Expanded(
              child: TextButton(
                onPressed: _chooseFile,
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Tooltip(
                      message: _file.path,
                      child: Text(
                        _file.path,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    Text(
                      '${mobileText(context, _file.area.label)} · ${_index + 1}/${widget.catalog.files.length}',
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                  ],
                ),
              ),
            ),
            IconButton(
              tooltip: mobileText(context, 'Next changed area'),
              icon: const Icon(Icons.chevron_right),
              onPressed: _index + 1 < widget.catalog.files.length
                  ? () => _select(_index + 1)
                  : null,
            ),
          ];
          final actions = <Widget>[
            if (widget.client.supportsWorkingTreeReadingDiff)
              MobileWorkingTreeReadingDiffMenu(
                hostId: widget.hostId,
                workspaceId: widget.workspaceId,
                relativePath: _file.path,
                area: _file.area,
                allowAllFiles: widget.reviewAllFiles,
              ),
            if (ref
                    .watch(hostConnectionControllerProvider(widget.hostId))
                    .value
                    ?.supportsWorkspaceGitFullContext ==
                true)
              IconButton(
                tooltip: mobileText(
                  context,
                  _fullContext ? 'Show patch context' : 'Show full file',
                ),
                icon: Icon(
                  _fullContext ? Icons.unfold_less : Icons.unfold_more,
                ),
                onPressed: () => setState(() {
                  _fullContext = !_fullContext;
                  _rememberSelection();
                }),
              ),
            IconButton(
              tooltip: mobileText(context, 'Refresh changed files'),
              icon: const Icon(Icons.refresh),
              onPressed: widget.catalogUpdating ? null : widget.refreshCatalog,
            ),
          ];
          final narrow =
              constraints.maxWidth < 400 ||
              MediaQuery.textScalerOf(context).scale(14) > 17;
          if (!narrow) return Row(children: [...navigation, ...actions]);
          return Column(
            children: [
              Row(children: navigation),
              Row(mainAxisAlignment: MainAxisAlignment.end, children: actions),
            ],
          );
        },
      ),
      if (widget.catalog.truncated)
        const Padding(
          padding: AleraTokens.contentPadding,
          child: MobileText(
            'Changed file list is limited. Only loaded paths are shown.',
          ),
        ),
      const Divider(height: 1),
      if (widget.catalogUpdating) ...[
        const LinearProgressIndicator(minHeight: 2),
        const MobileText('Showing cached changed files · Updating…'),
      ],
      Expanded(
        key: const ValueKey('working-tree-area-patch'),
        child: MobileWorkingTreePatchPane(
          key: ValueKey((
            widget.client,
            widget.hostId,
            widget.workspaceId,
            _file,
            _fullContext,
          )),
          client: widget.client,
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          relativePath: _file.path,
          area: _file.area,
          fullContext: _fullContext,
          refreshEpoch: widget.refreshEpoch,
          catalogUpdating: widget.catalogUpdating,
          editTargetBlocked: widget.editTargetBlocked,
          onFileSaved: widget.refreshCatalog,
          visitScope: widget.selectionKey.perspective,
          errorPrefix: 'Cannot load Git patch',
          emptyMessage: mobileText(
            context,
            'No {area} changes for this file.',
            {'area': mobileText(context, _file.area.label)},
          ),
        ),
      ),
    ],
  );
}

class _DiffAreaPicker extends StatefulWidget {
  const _DiffAreaPicker({required this.files, required this.selected});
  final List<_DiffAreaFile> files;
  final int selected;

  @override
  State<_DiffAreaPicker> createState() => _DiffAreaPickerState();
}

class _DiffAreaPickerState extends State<_DiffAreaPicker> {
  final _search = TextEditingController();

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final query = _search.text.toLowerCase().trim();
    final visible = [
      for (var i = 0; i < widget.files.length; i++)
        if (widget.files[i].path.toLowerCase().contains(query) ||
            widget.files[i].area.name.contains(query) ||
            mobileText(
              context,
              widget.files[i].area.label,
            ).toLowerCase().contains(query))
          i,
    ];
    return SizedBox(
      height: MediaQuery.sizeOf(context).height * .70,
      child: Column(
        children: [
          Padding(
            padding: AleraTokens.contentPadding,
            child: AleraSearchField(
              controller: _search,
              hintText: mobileText(context, 'Search changed files or areas'),
              onChanged: (_) => setState(() {}),
            ),
          ),
          Expanded(
            child: ListView.builder(
              itemCount: visible.length,
              itemBuilder: (context, index) {
                final i = visible[index];
                final file = widget.files[i];
                return ListTile(
                  selected: i == widget.selected,
                  title: Text(file.path),
                  subtitle: MobileText(file.area.label),
                  onTap: () => Navigator.pop(context, i),
                );
              },
            ),
          ),
        ],
      ),
    );
  }
}
