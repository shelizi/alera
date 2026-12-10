import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_browser_search.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// Read-only exact-path patch between commits in one registered Git worktree.
/// Navigation uses the original comparison's paths and fixed commit identities.
class WorkspaceGitRevisionPatchScreen extends ConsumerStatefulWidget {
  const WorkspaceGitRevisionPatchScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.baseCommit,
    required this.targetCommit,
    required this.relativePath,
    this.includeBranches = false,
    this.selectedTag,
    this.changedFiles = const [],
    this.changedFilesTruncated = false,
    this.embedded = false,
  });

  final String hostId;
  final String workspaceId;
  final String? baseCommit;
  final String targetCommit;
  final String relativePath;
  final bool includeBranches;
  final MobileGitSelectedTag? selectedTag;
  final List<MobileWorkspaceGitChangedFile> changedFiles;
  final bool changedFilesTruncated;
  final bool embedded;

  @override
  ConsumerState<WorkspaceGitRevisionPatchScreen> createState() =>
      _WorkspaceGitRevisionPatchScreenState();
}

class _WorkspaceGitRevisionPatchScreenState
    extends ConsumerState<WorkspaceGitRevisionPatchScreen> {
  static final Logger _logger = Logger('WorkspaceGitRevisionPatchScreen');
  late final List<MobileWorkspaceGitChangedFile> _files;
  late int _selected;
  late Future<MobileWorkspaceGitRevisionPatch> _patch;
  bool _fullContext = false;

  MobileWorkspaceGitChangedFile get _file => _files[_selected];
  String get _path => _file.relativePath;

  @override
  void initState() {
    super.initState();
    final byPath = <String, MobileWorkspaceGitChangedFile>{
      for (final file in widget.changedFiles) file.relativePath: file,
    };
    byPath.putIfAbsent(
      widget.relativePath,
      () => MobileWorkspaceGitChangedFile(
        relativePath: widget.relativePath,
        status: 'modified',
      ),
    );
    _files = List.unmodifiable(byPath.values);
    _selected = _files.indexWhere(
      (file) => file.relativePath == widget.relativePath,
    );
    _patch = _fetch(_path, fullContext: _fullContext);
  }

  Future<MobileWorkspaceGitRevisionPatch> _fetch(
    String path, {
    required bool fullContext,
  }) async {
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      final tag = widget.selectedTag;
      final result = tag != null
          ? await client.loadWorkspaceGitTagRevisionPatch(
              workspaceId: widget.workspaceId,
              tag: tag,
              baseCommit: widget.baseCommit,
              targetCommit: widget.targetCommit,
              relativePath: path,
              fullContext: fullContext,
            )
          : widget.includeBranches
          ? await client.loadWorkspaceGitBranchRevisionPatch(
              workspaceId: widget.workspaceId,
              baseCommit: widget.baseCommit,
              targetCommit: widget.targetCommit,
              relativePath: path,
              fullContext: fullContext,
            )
          : fullContext
          ? await client.loadWorkspaceGitRevisionFullContext(
              workspaceId: widget.workspaceId,
              baseCommit: widget.baseCommit,
              targetCommit: widget.targetCommit,
              relativePath: path,
            )
          : await client.loadWorkspaceGitRevisionPatch(
              workspaceId: widget.workspaceId,
              baseCommit: widget.baseCommit,
              targetCommit: widget.targetCommit,
              relativePath: path,
            );
      if (result.includeBranches != widget.includeBranches ||
          !sameMobileGitTag(widget.selectedTag, result.selectedTag) ||
          result.fullContext != fullContext ||
          result.relativePath != path ||
          result.baseCommit != widget.baseCommit ||
          result.targetCommit.toLowerCase() !=
              widget.targetCommit.toLowerCase()) {
        throw StateError(
          'Git patch does not match the selected file and commits.',
        );
      }
      return result;
    } on Object catch (error, trace) {
      _logger.warning('Could not load historical file patch', error, trace);
      rethrow;
    }
  }

  void _refresh() =>
      setState(() => _patch = _fetch(_path, fullContext: _fullContext));

  void _selectContext(bool fullContext) {
    setState(() {
      _fullContext = fullContext;
      _patch = _fetch(_path, fullContext: fullContext);
    });
  }

  void _select(int index) {
    if (index < 0 || index >= _files.length || index == _selected) return;
    setState(() {
      _selected = index;
      _patch = _fetch(_path, fullContext: _fullContext);
    });
  }

  Future<void> _chooseFile() async {
    final path = await showModalBottomSheet<String>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      builder: (_) => _ChangedFilePicker(
        files: _files,
        selectedPath: _path,
        truncated: widget.changedFilesTruncated,
      ),
    );
    if (!mounted || path == null) return;
    _select(_files.indexWhere((file) => file.relativePath == path));
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    primary: !widget.embedded,
    appBar: AppBar(
      primary: !widget.embedded,
      automaticallyImplyLeading: !widget.embedded,
      title: Text(
        'Diff: ${workspaceFileBaseName(_path)}',
        overflow: TextOverflow.ellipsis,
      ),
      actions: <Widget>[
        if (ref
                .watch(hostConnectionControllerProvider(widget.hostId))
                .value
                ?.supportsWorkspaceGitFullContext ==
            true)
          IconButton(
            tooltip: _fullContext ? 'Show patch context' : 'Show full file',
            icon: Icon(_fullContext ? Icons.unfold_less : Icons.unfold_more),
            onPressed: () => _selectContext(!_fullContext),
          ),
        IconButton(
          tooltip: 'Refresh historical diff',
          icon: const Icon(Icons.refresh),
          onPressed: _refresh,
        ),
      ],
    ),
    body: SafeArea(
      child: Column(
        children: [
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
            child: Row(
              children: [
                IconButton(
                  tooltip: 'Previous changed file',
                  icon: const Icon(Icons.chevron_left),
                  onPressed: _selected > 0
                      ? () => _select(_selected - 1)
                      : null,
                ),
                Expanded(
                  child: TextButton(
                    onPressed: _chooseFile,
                    child: Column(
                      mainAxisSize: .min,
                      children: [
                        Text(
                          _path,
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                        Text(
                          '${_selected + 1}/${_files.length}${widget.changedFilesTruncated ? '+' : ''} files',
                          style: Theme.of(context).textTheme.bodySmall,
                        ),
                      ],
                    ),
                  ),
                ),
                IconButton(
                  tooltip: 'Next changed file',
                  icon: const Icon(Icons.chevron_right),
                  onPressed: _selected + 1 < _files.length
                      ? () => _select(_selected + 1)
                      : null,
                ),
              ],
            ),
          ),
          if (_file.oldPath != null && _file.oldPath != _path)
            Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space12,
              ),
              child: Text(
                'From ${_file.oldPath}',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
          const Divider(height: 1),
          Expanded(
            child: FutureBuilder<MobileWorkspaceGitRevisionPatch>(
              future: _patch,
              builder: (context, snapshot) {
                // FutureBuilder retains the previous result during a new
                // request. Never display an old file under the new title.
                if (snapshot.connectionState != ConnectionState.done) {
                  return const Center(child: CircularProgressIndicator());
                }
                if (snapshot.hasError) {
                  return Center(
                    child: Padding(
                      padding: AleraTokens.contentPadding,
                      child: Column(
                        mainAxisSize: .min,
                        children: [
                          Text('Cannot read Git patch: ${snapshot.error}'),
                          TextButton(
                            onPressed: _refresh,
                            child: const Text('Retry'),
                          ),
                        ],
                      ),
                    ),
                  );
                }
                final revision = snapshot.data;
                if (revision == null || revision.relativePath != _path) {
                  return const Center(child: Text('No matching Git patch'));
                }
                return MobileGitPatchView(
                  key: ValueKey(_path),
                  patch: revision.patch,
                  truncated: revision.truncated,
                  fullContext: revision.fullContext,
                );
              },
            ),
          ),
        ],
      ),
    ),
  );
}

class const _ChangedFilePicker({
  required final List<MobileWorkspaceGitChangedFile> files,
  required final String selectedPath,
  required final bool truncated,
}) extends StatefulWidget {
  @override
  State<_ChangedFilePicker> createState() => _ChangedFilePickerState();
}

class _ChangedFilePickerState extends State<_ChangedFilePicker> {
  String _query = '';

  @override
  Widget build(BuildContext context) {
    final matches = filterMobileGitChangedFiles(widget.files, _query);
    return Padding(
      padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
      child: SizedBox(
        height: MediaQuery.sizeOf(context).height * 0.60,
        child: Column(
          children: [
            Padding(
              padding: AleraTokens.contentPadding,
              child: AleraSearchField(
                hintText: 'Find changed file',
                dense: true,
                onChanged: (value) => setState(() => _query = value),
              ),
            ),
            Text(
              '${matches.length} / ${widget.files.length}${widget.truncated ? '+' : ''} loaded files',
            ),
            Expanded(
              child: matches.isEmpty
                  ? const Center(child: Text('No matching changed files'))
                  : ListView.builder(
                      keyboardDismissBehavior:
                          ScrollViewKeyboardDismissBehavior.onDrag,
                      itemCount: matches.length,
                      itemBuilder: (context, index) {
                        final file = matches[index];
                        return ListTile(
                          key: ValueKey(file.relativePath),
                          selected: widget.selectedPath == file.relativePath,
                          leading: Icon(
                            widget.selectedPath == file.relativePath
                                ? Icons.check_circle_outline
                                : Icons.insert_drive_file_outlined,
                          ),
                          title: Text(
                            file.relativePath,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                          ),
                          subtitle: Text(
                            file.oldPath != null &&
                                    file.oldPath != file.relativePath
                                ? '${file.status} · ${file.oldPath}'
                                : file.status,
                          ),
                          onTap: () =>
                              Navigator.of(context).pop(file.relativePath),
                        );
                      },
                    ),
            ),
          ],
        ),
      ),
    );
  }
}
