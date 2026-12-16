import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_hosted_review.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_committed_ai_review.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_ai_review_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_browser_search.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_read_cache.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_changed_file_status_filter.dart';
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
    this.retainedReview,
    this.changedFiles = const [],
    this.changedFilesTruncated = false,
    this.initialStatus = MobileGitChangedFileStatus.all,
    this.embedded = false,
  });

  final String hostId;
  final String workspaceId;
  final String? baseCommit;
  final String targetCommit;
  final String relativePath;
  final bool includeBranches;
  final MobileGitSelectedTag? selectedTag;
  final MobileRetainedReviewDiffSelection? retainedReview;
  final List<MobileWorkspaceGitChangedFile> changedFiles;
  final bool changedFilesTruncated;
  final MobileGitChangedFileStatus initialStatus;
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
  late MobileGitChangedFileStatus _status;
  late Future<MobileWorkspaceGitRevisionPatch> _patch;
  bool _fullContext = false;
  late final _readCache = ref.read(mobileGitReadCacheProvider);
  MobileWorkspaceGitRevisionPatch? _displayPatch;
  Object? _displaySource;
  MobileGitReadKey? _displayKey;
  int _generation = 0;

  MobileGitReadKey _key(String path, bool fullContext) => (
    host: widget.hostId,
    workspace: widget.workspaceId,
    view: 'revisionPatch',
    perspective: (
      widget.baseCommit,
      widget.targetCommit,
      widget.includeBranches,
      widget.selectedTag?.name,
      widget.selectedTag?.objectOid,
      widget.selectedTag?.commitOid,
      widget.retainedReview?.identity,
      path,
      fullContext,
    ),
  );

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
    _status = widget.initialStatus.matches(_file)
        ? widget.initialStatus
        : MobileGitChangedFileStatus.all;
    _patch = _fetch(_path, fullContext: _fullContext, initial: true);
  }

  Future<MobileWorkspaceGitRevisionPatch> _fetch(
    String path, {
    required bool fullContext,
    bool initial = false,
  }) {
    final pending = _readPatch(
      path,
      fullContext: fullContext,
      initial: initial,
    );
    // A fast rejection can arrive before the next FutureBuilder frame.
    // Keep the original error available to the builder (and logger).
    pending.ignore();
    return pending;
  }

  Future<MobileWorkspaceGitRevisionPatch> _readPatch(
    String path, {
    required bool fullContext,
    required bool initial,
  }) async {
    final key = _key(path, fullContext);
    final generation = ++_generation;
    final base = widget.baseCommit;
    final target = widget.targetCommit;
    final tag = widget.selectedTag;
    final retained = widget.retainedReview;
    final includeBranches = widget.includeBranches;
    final knownSource = ref
        .read(hostConnectionControllerProvider(widget.hostId))
        .asData
        ?.value;
    if (retained != null ||
        _displayKey != key ||
        !identical(_displaySource, knownSource)) {
      _displayPatch = retained == null
          ? _readCache.peek<MobileWorkspaceGitRevisionPatch>(key, knownSource)
          : null;
      _displayKey = key;
      _displaySource = knownSource;
    }
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(key.host).future,
      );
      if (!mounted || generation != _generation) {
        throw StateError('Git patch request retired.');
      }
      if (!identical(_displaySource, client)) {
        _displayPatch = retained == null
            ? _readCache.peek<MobileWorkspaceGitRevisionPatch>(key, client)
            : null;
        _displaySource = client;
      }
      Future<MobileWorkspaceGitRevisionPatch> read() async {
        final result = retained != null
            ? await client.loadRetainedReviewPatch(
                retained,
                relativePath: path,
                fullContext: fullContext,
              )
            : tag != null
            ? await client.loadWorkspaceGitTagRevisionPatch(
                workspaceId: key.workspace,
                tag: tag,
                baseCommit: base,
                targetCommit: target,
                relativePath: path,
                fullContext: fullContext,
              )
            : includeBranches
            ? await client.loadWorkspaceGitBranchRevisionPatch(
                workspaceId: key.workspace,
                baseCommit: base,
                targetCommit: target,
                relativePath: path,
                fullContext: fullContext,
              )
            : fullContext
            ? await client.loadWorkspaceGitRevisionFullContext(
                workspaceId: key.workspace,
                baseCommit: base,
                targetCommit: target,
                relativePath: path,
              )
            : await client.loadWorkspaceGitRevisionPatch(
                workspaceId: key.workspace,
                baseCommit: base,
                targetCommit: target,
                relativePath: path,
              );
        if (result.includeBranches != includeBranches ||
            !sameMobileGitTag(tag, result.selectedTag) ||
            result.fullContext != fullContext ||
            result.relativePath != path ||
            result.baseCommit != base ||
            result.targetCommit.toLowerCase() != target.toLowerCase()) {
          throw StateError(
            'Git patch does not match the selected file and commits.',
          );
        }
        return result;
      }

      // A retained tab must prove it still owns the refs on every read;
      // do not display or join a stale cached patch after removal.
      final fresh = retained != null
          ? await read()
          : await _readCache.load<MobileWorkspaceGitRevisionPatch>(
              key,
              client,
              read,
              joinInitial: initial,
            );
      if (!mounted ||
          generation != _generation ||
          key != _key(_path, _fullContext) ||
          !identical(
            ref
                .read(hostConnectionControllerProvider(widget.hostId))
                .asData
                ?.value,
            client,
          )) {
        throw StateError('Git patch connection or scope changed.');
      }
      _displayPatch = fresh;
      _displaySource = client;
      return fresh;
    } on Object catch (error, trace) {
      _logger.warning('Could not load historical file patch', error, trace);
      rethrow;
    }
  }

  void _refresh() {
    setState(() {
      _patch = _fetch(_path, fullContext: _fullContext);
    });
  }

  void _selectContext(bool fullContext) {
    setState(() {
      _fullContext = fullContext;
      _patch = _fetch(_path, fullContext: fullContext, initial: true);
    });
  }

  void _select(int index, {MobileGitChangedFileStatus? status}) {
    if (index < 0 || index >= _files.length) return;
    if (index == _selected && (status == null || status == _status)) return;
    setState(() {
      if (status != null) _status = status;
      if (index == _selected) return;
      _selected = index;
      _patch = _fetch(_path, fullContext: _fullContext, initial: true);
    });
  }

  Future<void> _chooseFile() async {
    final choice = await showModalBottomSheet<_ChangedFileChoice>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      builder: (_) => _ChangedFilePicker(
        files: _files,
        selectedPath: _path,
        truncated: widget.changedFilesTruncated,
        initialStatus: _status,
      ),
    );
    if (!mounted || choice == null) return;
    _select(
      _files.indexWhere((file) => file.relativePath == choice.path),
      status: choice.status,
    );
  }

  @override
  Widget build(BuildContext context) {
    final navigationFiles = filterMobileGitChangedFiles(
      _files,
      '',
      status: _status,
    );
    final navigationIndex = navigationFiles.indexOf(_file);
    final source = ref
        .watch(hostConnectionControllerProvider(widget.hostId))
        .asData
        ?.value;
    return Scaffold(
      primary: !widget.embedded,
      appBar: AppBar(
        primary: !widget.embedded,
        automaticallyImplyLeading: !widget.embedded,
        title: Text(
          mobileText(context, 'Diff: {path}', {
            'path': workspaceFileBaseName(_path),
          }),
          overflow: TextOverflow.ellipsis,
        ),
        actions: <Widget>[
          if (widget.retainedReview == null &&
              source?.supportsCommittedAiReview == true)
            MobileGitAiReviewMenu(
              onSelected: (kind) {
                // Capture the selected file now, not when the new route builds.
                final selection = MobileCommittedAiReviewSelection(
                  workspaceId: widget.workspaceId,
                  baseCommit: widget.baseCommit?.toLowerCase(),
                  targetCommit: widget.targetCommit.toLowerCase(),
                  relativePath: _path,
                  includeBranches: widget.includeBranches,
                  selectedTag: widget.selectedTag,
                  kind: kind,
                );
                Navigator.of(context).push(
                  MaterialPageRoute<void>(
                    builder: (_) => WorkspaceGitAiReviewScreen(
                      hostId: widget.hostId,
                      selection: selection,
                    ),
                  ),
                );
              },
            ),
          if (widget.retainedReview != null
              ? source?.supportsWorkspaceGitRetainedReviewDiff == true
              : source?.supportsWorkspaceGitFullContext == true)
            IconButton(
              tooltip: mobileText(
                context,
                _fullContext ? 'Show patch context' : 'Show full file',
              ),
              icon: Icon(_fullContext ? Icons.unfold_less : Icons.unfold_more),
              onPressed: () => _selectContext(!_fullContext),
            ),
          IconButton(
            tooltip: mobileText(context, 'Refresh historical diff'),
            icon: const Icon(Icons.refresh),
            onPressed: _refresh,
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          children: [
            Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space8,
              ),
              child: Row(
                children: [
                  IconButton(
                    tooltip: mobileText(context, 'Previous changed file'),
                    icon: const Icon(Icons.chevron_left),
                    onPressed: navigationIndex > 0
                        ? () => _select(
                            _files.indexOf(
                              navigationFiles[navigationIndex - 1],
                            ),
                          )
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
                            mobileText(context, '{index}/{total} files', {
                              'index': navigationIndex + 1,
                              'total':
                                  '${navigationFiles.length}${widget.changedFilesTruncated ? '+' : ''}',
                            }),
                            style: Theme.of(context).textTheme.bodySmall,
                          ),
                          if (_status != MobileGitChangedFileStatus.all)
                            Text(
                              mobileText(
                                context,
                                MobileGitChangedFileStatusFilter.label(_status),
                              ),
                              style: Theme.of(context).textTheme.bodySmall,
                            ),
                        ],
                      ),
                    ),
                  ),
                  IconButton(
                    tooltip: mobileText(context, 'Next changed file'),
                    icon: const Icon(Icons.chevron_right),
                    onPressed: navigationIndex + 1 < navigationFiles.length
                        ? () => _select(
                            _files.indexOf(
                              navigationFiles[navigationIndex + 1],
                            ),
                          )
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
                  mobileText(context, 'From {path}', {'path': _file.oldPath}),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
            const Divider(height: 1),
            Expanded(
              child: FutureBuilder<MobileWorkspaceGitRevisionPatch>(
                future: _patch,
                builder: (context, snapshot) {
                  // Never show a cached patch for a different path, context,
                  // revision, workspace, or connection.
                  final revision =
                      _displayKey == _key(_path, _fullContext) &&
                          source != null &&
                          identical(source, _displaySource)
                      ? _displayPatch
                      : null;
                  final loading =
                      snapshot.connectionState != ConnectionState.done;
                  if (loading && revision == null) {
                    return const Center(child: CircularProgressIndicator());
                  }
                  if (snapshot.hasError) {
                    return Center(
                      child: Padding(
                        padding: AleraTokens.contentPadding,
                        child: Column(
                          mainAxisSize: .min,
                          children: [
                            MobileText(
                              'Cannot read Git patch: {error}',
                              values: {'error': snapshot.error},
                            ),
                            TextButton(
                              onPressed: _refresh,
                              child: const MobileText('Retry'),
                            ),
                          ],
                        ),
                      ),
                    );
                  }
                  if (revision == null || revision.relativePath != _path) {
                    return const Center(
                      child: MobileText('No matching Git patch'),
                    );
                  }
                  return Column(
                    children: [
                      if (loading) ...[
                        const LinearProgressIndicator(
                          semanticsLabel: 'Updating cached Git diff',
                        ),
                        const MobileText('Showing cached diff · Updating…'),
                      ],
                      Expanded(
                        key: ValueKey((_path, _fullContext)),
                        child: MobileGitPatchView(
                          patch: revision.patch,
                          truncated: revision.truncated,
                          fullContext: revision.fullContext,
                        ),
                      ),
                    ],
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

typedef _ChangedFileChoice = ({String path, MobileGitChangedFileStatus status});

class const _ChangedFilePicker({
  required final List<MobileWorkspaceGitChangedFile> files,
  required final String selectedPath,
  required final bool truncated,
  required final MobileGitChangedFileStatus initialStatus,
}) extends StatefulWidget {
  @override
  State<_ChangedFilePicker> createState() => _ChangedFilePickerState();
}

class _ChangedFilePickerState extends State<_ChangedFilePicker> {
  String _query = '';
  final _fileSearch = MobileGitChangedFileSearch();
  late MobileGitChangedFileStatus _status = widget.initialStatus;

  @override
  Widget build(BuildContext context) {
    final matches = _fileSearch.filter(widget.files, _query, status: _status);
    return Padding(
      padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
      child: SizedBox(
        height: MediaQuery.sizeOf(context).height * 0.60,
        child: Column(
          children: [
            Padding(
              padding: AleraTokens.contentPadding,
              child: AleraSearchField(
                hintText: mobileText(context, 'Find changed file'),
                dense: true,
                onChanged: (value) => setState(() => _query = value),
              ),
            ),
            Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space12,
              ),
              child: Row(
                children: [
                  Expanded(
                    child: MobileGitChangedFileStatusFilter(
                      selected: _status,
                      onChanged: (value) => setState(() => _status = value),
                    ),
                  ),
                  const SizedBox(width: AleraTokens.space8),
                  Text(
                    mobileText(context, '{count} / {total} loaded files', {
                      'count': matches.length,
                      'total':
                          '${widget.files.length}${widget.truncated ? '+' : ''}',
                    }),
                  ),
                ],
              ),
            ),
            Expanded(
              child: matches.isEmpty
                  ? const Center(child: MobileText('No matching changed files'))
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
                          onTap: () => Navigator.of(context)
                              .pop((path: file.relativePath, status: _status)),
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
