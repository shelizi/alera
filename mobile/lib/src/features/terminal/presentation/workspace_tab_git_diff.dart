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
  });

  final String hostId;
  final String workspaceId;
  final WorkspaceTabSummary tab;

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
      final client = connection.value;
      if (client == null) {
        return connection.hasError
            ? _DiffTabMessage('Could not connect to Host: ${connection.error}')
            : const Center(child: CircularProgressIndicator());
      }
      if (!client.supportsWorkspaceGitDiffArea) {
        return const _DiffTabMessage(
          'Update the Host for staged, unstaged and untracked diffs.',
        );
      }
      return _DesktopWorkingTreeDiff(
        key: ValueKey(client),
        hostId: hostId,
        workspaceId: workspaceId,
        path: path as String?,
        area: selectedArea,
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
          'Could not connect to Host: ${connection.error}',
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
  const _DiffTabMessage(this.message, {this.onRetry});

  final String message;
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: AleraTokens.contentPadding,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(message, textAlign: TextAlign.center),
          if (onRetry != null)
            TextButton.icon(
              icon: const Icon(Icons.refresh),
              label: const Text('Retry'),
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
  });

  final String hostId;
  final String workspaceId;
  final String? base;
  final String target;
  final String? path;
  final bool includeBranches;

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

  Future<MobileWorkspaceGitComparison> _fetch() async {
    final client = await ref.read(
      hostConnectionControllerProvider(widget.hostId).future,
    );
    final result = widget.includeBranches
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
    if (result.baseCommit != widget.base ||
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
            'Cannot compare commits: ${snapshot.error}',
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

class _DesktopWorkingTreeDiff extends ConsumerStatefulWidget {
  const _DesktopWorkingTreeDiff({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.path,
    required this.area,
  });

  final String hostId;
  final String workspaceId;
  final String? path;
  final MobileGitDiffArea? area;

  @override
  ConsumerState<_DesktopWorkingTreeDiff> createState() =>
      _DesktopWorkingTreeDiffState();
}

class _DesktopWorkingTreeDiffState
    extends ConsumerState<_DesktopWorkingTreeDiff> {
  late Future<_DiffAreaCatalog> _catalog;

  @override
  void initState() {
    super.initState();
    _catalog = _fetchCatalog();
  }

  Future<_DiffAreaCatalog> _fetchCatalog() async {
    final client = await ref.read(
      hostConnectionControllerProvider(widget.hostId).future,
    );
    if (!client.supportsWorkspaceGitDiffArea) {
      throw UnsupportedError(
        'Update the Host for staged, unstaged and untracked diffs.',
      );
    }
    final path = widget.path;
    final area = widget.area;
    if (path != null && area != null) {
      return (files: [(path: path, area: area)], truncated: false);
    }
    if (path != null) {
      // All areas of a single file, including areas outside the status page.
      return (
        files: [
          for (final area in MobileGitDiffArea.values) (path: path, area: area),
        ],
        truncated: false,
      );
    }
    if (!client.supportsWorkspaceGitStatus) {
      throw UnsupportedError('Update the Host for the changed file list.');
    }
    final status = await client.loadWorkspaceGitStatus(widget.workspaceId);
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
    builder: (context, snapshot) {
      if (snapshot.connectionState != ConnectionState.done) {
        return const Center(child: CircularProgressIndicator());
      }
      if (snapshot.hasError) {
        return _DiffTabMessage(
          'Could not open working-tree diff: ${snapshot.error}',
          onRetry: () => setState(() => _catalog = _fetchCatalog()),
        );
      }
      final catalog = snapshot.requireData;
      if (catalog.files.isEmpty) {
        return _DiffTabMessage(
          catalog.truncated
              ? 'No displayable changed files.'
              : 'No working-tree changes',
          onRetry: () => setState(() => _catalog = _fetchCatalog()),
        );
      }
      return _WorkingTreeAreaPatch(
        key: ValueKey(_catalog),
        hostId: widget.hostId,
        workspaceId: widget.workspaceId,
        catalog: catalog,
        refreshCatalog: () => setState(() => _catalog = _fetchCatalog()),
      );
    },
  );
}

class _WorkingTreeAreaPatch extends ConsumerStatefulWidget {
  const _WorkingTreeAreaPatch({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.catalog,
    required this.refreshCatalog,
  });

  final String hostId;
  final String workspaceId;
  final _DiffAreaCatalog catalog;
  final VoidCallback refreshCatalog;

  @override
  ConsumerState<_WorkingTreeAreaPatch> createState() =>
      _WorkingTreeAreaPatchState();
}

class _WorkingTreeAreaPatchState extends ConsumerState<_WorkingTreeAreaPatch> {
  int _index = 0;
  bool _fullContext = false;
  late Future<MobileWorkspaceFileDiff> _patch;

  _DiffAreaFile get _file => widget.catalog.files[_index];

  @override
  void initState() {
    super.initState();
    _patch = _fetch(_file, _fullContext);
  }

  Future<MobileWorkspaceFileDiff> _fetch(
    _DiffAreaFile file,
    bool fullContext,
  ) async {
    final client = await ref.read(
      hostConnectionControllerProvider(widget.hostId).future,
    );
    final result = await client.diffWorkspaceFileArea(
      workspaceId: widget.workspaceId,
      relativePath: file.path,
      area: file.area,
      fullContext: fullContext,
    );
    if (result.relativePath != file.path ||
        result.area != file.area.name ||
        result.fullContext != fullContext) {
      throw StateError('Git patch does not match the selected file and area.');
    }
    return result;
  }

  void _select(int index) {
    if (index < 0 || index >= widget.catalog.files.length || index == _index) {
      return;
    }
    setState(() {
      _index = index;
      _patch = _fetch(_file, _fullContext);
    });
  }

  Future<void> _chooseFile() async {
    final selected = await showModalBottomSheet<int>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      builder: (_) =>
          _DiffAreaPicker(files: widget.catalog.files, selected: _index),
    );
    if (mounted && selected != null) _select(selected);
  }

  @override
  Widget build(BuildContext context) => Column(
    children: [
      LayoutBuilder(
        builder: (context, constraints) {
          final navigation = <Widget>[
            IconButton(
              tooltip: 'Previous changed area',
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
                      '${_file.area.label} · ${_index + 1}/${widget.catalog.files.length}',
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                  ],
                ),
              ),
            ),
            IconButton(
              tooltip: 'Next changed area',
              icon: const Icon(Icons.chevron_right),
              onPressed: _index + 1 < widget.catalog.files.length
                  ? () => _select(_index + 1)
                  : null,
            ),
          ];
          final actions = <Widget>[
            if (ref
                    .watch(hostConnectionControllerProvider(widget.hostId))
                    .value
                    ?.supportsWorkspaceGitFullContext ==
                true)
              IconButton(
                tooltip: _fullContext ? 'Show patch context' : 'Show full file',
                icon: Icon(
                  _fullContext ? Icons.unfold_less : Icons.unfold_more,
                ),
                onPressed: () => setState(() {
                  _fullContext = !_fullContext;
                  _patch = _fetch(_file, _fullContext);
                }),
              ),
            IconButton(
              tooltip: 'Refresh changed files',
              icon: const Icon(Icons.refresh),
              onPressed: widget.refreshCatalog,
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
          child: Text(
            'Changed file list is limited. Only loaded paths are shown.',
          ),
        ),
      const Divider(height: 1),
      Expanded(
        child: FutureBuilder(
          future: _patch,
          builder: (context, snapshot) {
            if (snapshot.connectionState != ConnectionState.done) {
              return const Center(child: CircularProgressIndicator());
            }
            if (snapshot.hasError) {
              return _DiffTabMessage(
                'Cannot load Git patch: ${snapshot.error}',
                onRetry: () =>
                    setState(() => _patch = _fetch(_file, _fullContext)),
              );
            }
            final diff = snapshot.requireData;
            return MobileGitPatchView(
              key: ValueKey((_file, _fullContext)),
              patch: diff.patch,
              snapshot: diff,
              truncated: diff.truncated,
              fullContext: diff.fullContext,
              emptyMessage: 'No ${_file.area.name} changes for this file.',
            );
          },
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
            widget.files[i].area.name.contains(query))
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
              hintText: 'Search changed files or areas',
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
                  subtitle: Text(file.area.label),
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
