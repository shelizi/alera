import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/layout/workspace_panel_scope.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_change_selection.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_read_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_change_observer.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_list_projection.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_branch_switch.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_diff_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_ai_review_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_history_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_hosted_reviews_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_checkout_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_commit_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_sync_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_stash_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_branch_manager_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_integration_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_refs_screen.dart';
import 'package:alera_mobile/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// Mobile source control supports guarded staging, reviewed staged commits,
/// branch switching and read-only history.
class const WorkspaceGitStatusScreen({
  super.key,
  required final String hostId,
  required final String workspaceId,
  required final String workspaceName,
  final int refreshRevision = 0,
  final bool Function(String path)? editTargetBlocked,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceGitStatusScreen> createState() =>
      _WorkspaceGitStatusScreenState();
}

class _WorkspaceGitStatusScreenState
    extends ConsumerState<WorkspaceGitStatusScreen> {
  static final Logger _logger = Logger('WorkspaceGitStatusScreen');
  late Future<MobileWorkspaceGitStatus> _status;
  bool _mutating = false;
  bool _refreshing = false;
  bool _confirmingBatch = false;
  bool _confirmingIgnore = false;
  bool _pendingPanelRefresh = false;
  bool _panelRefreshScheduled = false;
  late final _changeObserver = MobileWorkspaceChangeObserver(
    onChanged: _onHostFilesChanged,
  );

  void _onHostFilesChanged() {
    if (!mounted) return;
    _readCache.invalidate(_cacheKey);
    setState(() => _pendingPanelRefresh = true);
  }

  @override
  void didUpdateWidget(covariant WorkspaceGitStatusScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.refreshRevision != widget.refreshRevision) {
      _pendingPanelRefresh = true;
    }
  }

  bool? _selectionStage;
  final _selected = <String, MobileWorkspaceGitStatusEntry>{};
  final _filter = TextEditingController();
  final _projectionCache = MobileGitStatusProjectionCache();

  bool get _selecting => _selectionStage != null;
  late final _readCache = ref.read(mobileGitReadCacheProvider);
  MobileGitReadKey get _cacheKey => (
    host: widget.hostId,
    workspace: widget.workspaceId,
    view: 'status',
    perspective: null,
  );
  MobileWorkspaceGitStatus? _displayStatus;
  Object? _displaySource;
  bool _displayIsPreview = false;
  bool _statusReady = false;
  bool _readingStatus = false;
  int _readGeneration = 0;

  bool get _busy =>
      _mutating ||
      _refreshing ||
      _pendingPanelRefresh ||
      !_statusReady ||
      !identical(
        _displaySource,
        ref.read(hostConnectionControllerProvider(widget.hostId)).asData?.value,
      );

  @override
  void dispose() {
    _changeObserver.dispose();
    _filter.dispose();
    super.dispose();
  }

  void _clearSelection() {
    _selectionStage = null;
    _selected.clear();
    _filter.clear();
  }

  void _exitSelection() {
    if (_mutating || _refreshing || _confirmingBatch) return;
    FocusManager.instance.primaryFocus?.unfocus();
    setState(_clearSelection);
  }

  void _beginSelection(bool stage, [MobileWorkspaceGitStatusEntry? item]) {
    if (_busy || _confirmingBatch) return;
    if (item != null && !isSelectableGitChange(item, stage)) return;
    setState(() {
      _clearSelection();
      _selectionStage = stage;
      if (item != null) _selected[item.relativePath] = item;
    });
  }

  void _toggleSelected(MobileWorkspaceGitStatusEntry item) {
    final stage = _selectionStage;
    if (stage == null ||
        _busy ||
        _confirmingBatch ||
        !isSelectableGitChange(item, stage)) {
      return;
    }
    setState(() {
      if (_selected.remove(item.relativePath) == null) {
        _selected[item.relativePath] = item;
      }
    });
  }

  void _toggleVisible(List<MobileWorkspaceGitStatusEntry> items) {
    if (_busy || _confirmingBatch || items.isEmpty) return;
    final allSelected = items.every(
      (item) => _selected.containsKey(item.relativePath),
    );
    setState(() {
      for (final item in items) {
        if (allSelected) {
          _selected.remove(item.relativePath);
        } else {
          _selected[item.relativePath] = item;
        }
      }
    });
  }

  @override
  void initState() {
    super.initState();
    final source = ref
        .read(hostConnectionControllerProvider(widget.hostId))
        .asData
        ?.value;
    _displayStatus = _readCache.peek<MobileWorkspaceGitStatus>(
      _cacheKey,
      source,
    );
    _displaySource = source;
    _status = _startStatusRead(initial: true);
  }

  Future<MobileWorkspaceGitStatus> _startStatusRead({bool initial = false}) {
    final generation = ++_readGeneration;
    _statusReady = false;
    _readingStatus = true;
    final future = _fetchStatus(generation, initial: initial);
    void wakePending() {
      if (!mounted || generation != _readGeneration) return;
      _readingStatus = false;
      if (_pendingPanelRefresh) setState(() {});
    }

    future.then<void>(
      (_) => wakePending(),
      onError: (Object _, StackTrace _) => wakePending(),
    );
    return future;
  }

  Future<MobileWorkspaceGitStatus> _fetchStatus(
    int generation, {
    required bool initial,
  }) async {
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!mounted || generation != _readGeneration) {
        throw StateError('Git status request retired');
      }
      if (!identical(_displaySource, client)) {
        _displayStatus = _readCache.peek<MobileWorkspaceGitStatus>(
          _cacheKey,
          client,
        );
        _displaySource = client;
        _displayIsPreview = false;
      }
      final previous = _displayIsPreview ? null : _displayStatus;
      // An optional preview must never delay or overwrite the full read.
      bool fullFinished = false;
      Future<void> loadPreview() async {
        try {
          if (client.supportsWorkspaceGitStatusPreview) {
            final preview = await client.loadWorkspaceGitStatusPreview(
              widget.workspaceId,
            );
            if (!fullFinished &&
                mounted &&
                generation == _readGeneration &&
                identical(
                  ref
                      .read(hostConnectionControllerProvider(widget.hostId))
                      .asData
                      ?.value,
                  client,
                )) {
              setState(() {
                _displayStatus = preview;
                _displaySource = client;
                _displayIsPreview = true;
              });
            }
          }
        } on Object catch (error, trace) {
          _logger.fine('Git status preview unavailable', error, trace);
        }
      }

      if (initial && previous == null) {
        unawaited(loadPreview());
      }
      final MobileWorkspaceGitStatus result;
      try {
        result = await _readCache.load<MobileWorkspaceGitStatus>(
          _cacheKey,
          client,
          () async => reuseMobileGitStatusRows(
            previous,
            await client.loadWorkspaceGitStatus(
              widget.workspaceId,
              initial: initial,
            ),
          ),
          joinInitial: initial,
        );
      } finally {
        fullFinished = true;
      }
      if (!mounted ||
          generation != _readGeneration ||
          !identical(
            ref
                .read(hostConnectionControllerProvider(widget.hostId))
                .asData
                ?.value,
            client,
          )) {
        throw StateError('Git status connection changed');
      }
      _displayStatus = result;
      _displaySource = client;
      _displayIsPreview = false;
      _statusReady = true;
      return result;
    } on Object catch (error, stackTrace) {
      _logger.warning('Could not load mobile Git status', error, stackTrace);
      rethrow;
    }
  }

  Future<void> _refresh() async {
    if (!mounted || _refreshing) return;
    final previousSource = _displaySource;
    final next = _startStatusRead();
    setState(() {
      _status = next;
      _refreshing = true;
    });
    try {
      final current = await next;
      if (!mounted || !identical(_status, next)) return;
      final stage = _selectionStage;
      if (stage != null &&
          _selected.isNotEmpty &&
          (!identical(previousSource, _displaySource) ||
              !matchesGitBatchSelection(
                _selected.values,
                current,
                stage: stage,
              ))) {
        setState(_clearSelection);
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText(
              'Changes were updated. Select the files again.',
            ),
          ),
        );
      }
    } on Object {
      // FutureBuilder presents the status-read error, not a mutation failure.
      if (mounted && identical(_status, next)) setState(_clearSelection);
    } finally {
      if (mounted && identical(_status, next)) {
        setState(() => _refreshing = false);
      }
    }
  }

  bool _canIgnore(MobileWorkspaceGitStatusEntry item) =>
      item.untracked &&
      !item.staged &&
      item.relativePath.split('/').last.toLowerCase() != '.gitignore';

  Future<void> _ignore(MobileWorkspaceGitStatusEntry item) async {
    if (_busy || _confirmingBatch || !_canIgnore(item)) return;
    setState(() => _mutating = true);
    var attempted = false;
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      final review = await client.reviewWorkspaceGitIgnore(
        widget.workspaceId,
        item.relativePath,
      );
      if (!mounted ||
          !identical(
            ref.read(hostConnectionControllerProvider(widget.hostId)).value,
            client,
          ) ||
          review.workspaceId != widget.workspaceId ||
          review.relativePath != item.relativePath) {
        return;
      }
      setState(() => _confirmingIgnore = true);
      final approved = await showDialog<bool>(
        context: context,
        builder: (_) => AleraConfirmDialog(
          title: mobileText(context, 'Add to .gitignore?'),
          message: mobileText(
            context,
            'File: {path}\n\nRule: {pattern}\n\nAppend this rule to the root .gitignore. The file is kept on disk and the index is unchanged.',
            {'path': item.relativePath, 'pattern': review.pattern},
          ),
          confirmLabel: mobileText(context, 'Add rule'),
          cancelLabel: mobileText(context, 'Cancel'),
        ),
      );
      if (!mounted ||
          approved != true ||
          !identical(
            ref.read(hostConnectionControllerProvider(widget.hostId)).value,
            client,
          )) {
        return;
      }
      setState(() => _confirmingIgnore = false);
      attempted = true;
      final result = await client.ignoreWorkspaceGitFile(review);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(
              result.ignored
                  ? (result.added ? 'Added to .gitignore' : 'Already ignored')
                  : 'Rule saved or already present, but a different ignore rule overrides it.',
            ),
          ),
        );
      }
    } on Object catch (error, trace) {
      _logger.warning(
        'Git ignore not confirmed (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(
              attempted
                  ? 'Ignore not confirmed. Refresh Git status before retrying.'
                  : 'Cannot review this file for ignore. Refresh Git status.',
            ),
          ),
        );
      }
    } finally {
      if (mounted) {
        try {
          await _refresh();
        } on Object {
          /* FutureBuilder displays the error. */
        }
        if (mounted) {
          setState(() {
            _mutating = false;
            _confirmingIgnore = false;
          });
        }
      }
    }
  }

  Future<void> _discard(MobileWorkspaceGitStatusEntry item) async {
    if (_mutating || !item.unstaged || item.status != 'modified') return;
    setState(() => _mutating = true);
    var attempted = false;
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      final review = await client.reviewWorkspaceGitDiscard(
        widget.workspaceId,
        item.relativePath,
      );
      if (!mounted) return;
      final approved = await showDialog<bool>(
        context: context,
        builder: (_) => AleraConfirmDialog(
          title: mobileText(context, 'Discard unstaged changes?'),
          message: mobileText(
            context,
            'Permanently discard the current unstaged edits to {path}? The staged version will be restored and the index will stay unchanged.',
            {'path': item.relativePath},
          ),
          confirmLabel: mobileText(context, 'Discard'),
          cancelLabel: mobileText(context, 'Cancel'),
        ),
      );
      if (!mounted || approved != true) return;
      attempted = true;
      await client.discardWorkspaceGitChanges(review);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: MobileText('Unstaged changes discarded')),
        );
      }
    } on Object catch (error, trace) {
      _logger.warning(
        'Git discard not confirmed (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(
              attempted
                  ? 'Discard not confirmed. Review Git status before retrying.'
                  : 'Cannot review this file for discard. Refresh or use desktop Git.',
            ),
          ),
        );
      }
    } finally {
      if (mounted) {
        try {
          await _refresh();
        } on Object {
          /* FutureBuilder displays the error. */
        }
        if (mounted) setState(() => _mutating = false);
      }
    }
  }

  Future<void> _openFile(
    MobileWorkspaceGitStatusEntry item, {
    required bool stagedGroup,
    required bool scoped,
  }) async {
    final area = !scoped
        ? null
        : stagedGroup
        ? MobileGitDiffArea.staged
        : item.untracked
        ? MobileGitDiffArea.untracked
        : MobileGitDiffArea.unstaged;
    await Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => area == null && item.status == 'added'
            ? WorkspaceFileViewerScreen(
                hostId: widget.hostId,
                workspaceId: widget.workspaceId,
                relativePath: item.relativePath,
              )
            : WorkspaceFileDiffScreen(
                hostId: widget.hostId,
                workspaceId: widget.workspaceId,
                relativePath: item.relativePath,
                area: area,
                editTargetBlocked: widget.editTargetBlocked,
              ),
      ),
    );
    if (mounted) await _refresh();
  }

  Future<void> _setStaged(
    MobileWorkspaceGitStatusEntry item,
    bool stage,
  ) async {
    if (_mutating || item.status == 'conflict' || item.status == 'renamed') {
      return;
    }
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: MobileText(
          stage ? 'Stage file changes?' : 'Unstage file changes?',
        ),
        content: Text(
          stage
              ? mobileText(
                  context,
                  'Stage the current host version of {path}? The file may have changed since the last refresh.',
                  {'path': item.relativePath},
                )
              : mobileText(
                  context,
                  'Remove {path} from the Git staging area? Working files will not be changed.',
                  {'path': item.relativePath},
                ),
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const MobileText('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: MobileText(stage ? 'Stage' : 'Unstage'),
          ),
        ],
      ),
    );
    if (confirmed != true || !mounted || _mutating) return;
    setState(() => _mutating = true);
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      await client.stageWorkspaceFile(
        workspaceId: widget.workspaceId,
        relativePath: item.relativePath,
        stage: stage,
      );
      if (mounted) await _refresh();
    } on Object catch (error, trace) {
      _logger.warning('Git staging action failed', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: MobileText(
              'Git staging failed: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  Future<void> _setBatch(
    List<MobileWorkspaceGitStatusEntry> items,
    bool stage,
  ) async {
    if (_busy || _confirmingBatch || items.isEmpty) return;
    final paths = items
        .map((item) => item.relativePath)
        .toList(growable: false);
    if (paths.length > 200 ||
        paths.toSet().length != paths.length ||
        items.any((item) => !isSelectableGitChange(item, stage))) {
      return;
    }
    _confirmingBatch = true;
    FocusManager.instance.primaryFocus?.unfocus();
    bool? approved;
    try {
      approved = await showDialog<bool>(
        context: context,
        builder: (dialogContext) => AlertDialog(
          title: MobileText(
            stage ? 'Stage selected files?' : 'Unstage selected files?',
          ),
          content: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  stage
                      ? mobileText(
                          dialogContext,
                          'Stage the current Host versions of {count} files. Contents may have changed since review.',
                          {'count': paths.length},
                        )
                      : mobileText(
                          dialogContext,
                          'Remove {count} files from the index. Working files remain unchanged.',
                          {'count': paths.length},
                        ),
                ),
                const SizedBox(height: 12),
                for (final path in paths)
                  Padding(
                    padding: const EdgeInsets.only(bottom: 4),
                    child: Text(path),
                  ),
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(dialogContext, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(dialogContext, true),
              child: MobileText(stage ? 'Stage' : 'Unstage'),
            ),
          ],
        ),
      );
    } finally {
      _confirmingBatch = false;
    }
    if (!mounted || approved != true || _busy || _selectionStage != stage) {
      return;
    }
    setState(() => _mutating = true);
    var attempted = false;
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!client.supportsWorkspaceGitBatch) {
        throw StateError('Batch staging unavailable.');
      }
      final current = await client.loadWorkspaceGitStatus(widget.workspaceId);
      if (!mounted) return;
      if (!matchesGitBatchSelection(items, current, stage: stage)) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText(
              'Selected changes have changed. No batch was sent.',
            ),
          ),
        );
        return;
      }
      attempted = true;
      await client.stageWorkspaceFiles(
        workspaceId: widget.workspaceId,
        relativePaths: paths,
        stage: stage,
      );
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(
              mobileText(
                context,
                stage ? '{count} files staged' : '{count} files unstaged',
                {'count': paths.length},
              ),
            ),
          ),
        );
      }
    } on Object catch (error, trace) {
      _logger.warning(
        'Batch staging not confirmed (${error.runtimeType})',
        null,
        trace,
      );
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(
              attempted
                  ? 'Batch not confirmed. Review the refreshed Git status before retrying.'
                  : 'Could not verify selected changes. No batch was sent.',
            ),
          ),
        );
      }
    } finally {
      if (mounted) {
        setState(_clearSelection);
        await _refresh();
        if (mounted) setState(() => _mutating = false);
      }
    }
  }

  Widget _selectionContent(
    MobileGitStatusProjection projection, {
    required bool stage,
    required bool canDiffArea,
  }) {
    final query = _filter.text.trim().toLowerCase();
    final selection = projection.selection(stage, query);
    final visible = selection.visible;
    final eligible = selection.eligible;
    final allSelected =
        eligible.isNotEmpty &&
        eligible.every((item) => _selected.containsKey(item.relativePath));
    final hiddenCount = _selected.keys
        .where((path) => !path.toLowerCase().contains(query))
        .length;
    return CustomScrollView(
      keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
      slivers: [
        SliverToBoxAdapter(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(12, 8, 12, 4),
                child: TextField(
                  controller: _filter,
                  textInputAction: TextInputAction.done,
                  onSubmitted: (_) =>
                      FocusManager.instance.primaryFocus?.unfocus(),
                  enabled: !_busy,
                  maxLines: 1,
                  decoration: InputDecoration(
                    hintText: mobileText(context, 'Filter changed files'),
                    prefixIcon: const Icon(Icons.search),
                    suffixIcon: _filter.text.isEmpty
                        ? null
                        : IconButton(
                            tooltip: mobileText(
                              context,
                              'Clear changed file filter',
                            ),
                            icon: const Icon(Icons.close),
                            onPressed: _busy
                                ? null
                                : () => setState(_filter.clear),
                          ),
                  ),
                  onChanged: (_) => setState(() {}),
                ),
              ),
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 12),
                child: Text(
                  stage
                      ? 'Select unstaged or untracked files'
                      : 'Select staged files',
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ),
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8),
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        '${eligible.length} selectable${hiddenCount > 0 ? ' · $hiddenCount selected outside filter' : ''}',
                        style: Theme.of(context).textTheme.bodySmall,
                      ),
                    ),
                    TextButton(
                      onPressed: _busy || eligible.isEmpty
                          ? null
                          : () => _toggleVisible(eligible),
                      child: Text(
                        mobileText(
                          context,
                          allSelected ? 'Deselect visible' : 'Select visible',
                        ),
                      ),
                    ),
                  ],
                ),
              ),
              const Divider(height: 1),
            ],
          ),
        ),
        if (visible.isEmpty)
          const SliverFillRemaining(
            hasScrollBody: false,
            child: Center(child: MobileText('No matching changed files')),
          )
        else
          SliverList.builder(
            itemCount: visible.length,
            itemBuilder: (context, index) {
              final item = visible[index];
              final selectable = isSelectableGitChange(item, stage);
              final checked = _selected.containsKey(item.relativePath);
              return ListTile(
                key: ValueKey(('select', item.relativePath)),
                contentPadding: const EdgeInsets.symmetric(horizontal: 8),
                leading: Checkbox(
                  value: checked,
                  onChanged: _busy || !selectable
                      ? null
                      : (_) => _toggleSelected(item),
                ),
                title: Text(
                  item.relativePath,
                  maxLines: 3,
                  overflow: TextOverflow.ellipsis,
                ),
                subtitle: Text(
                  selectable
                      ? _statusLabel(item.status)
                      : 'Review in desktop Git',
                ),
                onTap: _busy || !selectable
                    ? null
                    : () => _toggleSelected(item),
                trailing: IconButton(
                  tooltip: mobileText(context, 'Review {path}', {
                    'path': item.relativePath,
                  }),
                  icon: const Icon(Icons.difference_outlined),
                  onPressed: _busy
                      ? null
                      : () {
                          FocusManager.instance.primaryFocus?.unfocus();
                          _openFile(
                            item,
                            stagedGroup: !stage,
                            scoped: canDiffArea,
                          );
                        },
                ),
              );
            },
          ),
      ],
    );
  }

  Future<void> _openBranches() async {
    if (_busy) return;
    setState(() => _mutating = true);
    try {
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => WorkspaceGitBranchManagerScreen(
            hostId: widget.hostId,
            workspaceId: widget.workspaceId,
            workspaceName: widget.workspaceName,
          ),
        ),
      );
      if (mounted) {
        ref.invalidate(workspaceListControllerProvider(widget.hostId));
        await _refresh();
      }
    } on Object {
      /* FutureBuilder displays the error. */
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  Future<void> _openStash() async {
    if (_mutating) return;
    await Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => WorkspaceGitStashScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
        ),
      ),
    );
    if (mounted) {
      try {
        await _refresh();
      } on Object {
        /* FutureBuilder displays the error. */
      }
    }
  }

  Future<void> _openSync() async {
    if (_mutating) return;
    await Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => WorkspaceGitSyncScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
        ),
      ),
    );
    if (mounted) {
      try {
        await _refresh();
      } on Object {
        /* FutureBuilder displays the error. */
      }
    }
  }

  Future<void> _openCommit() async {
    if (_mutating) return;
    await Navigator.of(context).push(
      MaterialPageRoute<void>(
        builder: (_) => WorkspaceGitCommitScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
        ),
      ),
    );
    if (mounted) {
      try {
        await _refresh();
      } on Object {
        /* FutureBuilder displays the error. */
      }
    }
  }

  Future<void> _openGitTags() async {
    if (_busy) return;
    setState(() => _mutating = true);
    try {
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => WorkspaceGitRefsScreen(
            hostId: widget.hostId,
            workspaceId: widget.workspaceId,
          ),
        ),
      );
      if (mounted) await _refresh();
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  Future<void> _openIntegration() async {
    if (_busy) return;
    setState(() => _mutating = true);
    try {
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => WorkspaceGitIntegrationScreen(
            hostId: widget.hostId,
            workspaceId: widget.workspaceId,
          ),
        ),
      );
      if (mounted) await _refresh();
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  Future<void> _restoreCheckout() async {
    if (_busy) return;
    setState(() => _mutating = true);
    try {
      await Navigator.of(context).push<bool>(
        MaterialPageRoute(
          builder: (_) => WorkspaceGitCheckoutScreen(
            hostId: widget.hostId,
            workspaceId: widget.workspaceId,
          ),
        ),
      );
      if (mounted) await _refresh();
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  Future<void> _switchBranch(WorkspaceSummary workspace) async {
    if (_mutating) return;
    setState(() => _mutating = true);
    try {
      final switched = await showSwitchWorkspaceBranch(
        context,
        ref,
        hostId: widget.hostId,
        workspace: workspace,
      );
      if (mounted && switched != null) await _refresh();
    } on Object catch (error, trace) {
      _logger.warning('Branch switch not confirmed', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: MobileText(
              'Branch switch not confirmed: {error}',
              values: {'error': error},
            ),
          ),
        );
        // A timeout may hide a successful checkout. Never retry automatically.
        ref.invalidate(workspaceListControllerProvider(widget.hostId));
        try {
          await _refresh();
        } on Object {
          /* FutureBuilder displays the error. */
        }
      }
    } finally {
      if (mounted) setState(() => _mutating = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    if (_pendingPanelRefresh &&
        !_panelRefreshScheduled &&
        !_mutating &&
        !_refreshing &&
        !_readingStatus &&
        !_confirmingBatch &&
        !_confirmingIgnore &&
        WorkspacePanelScope.routeIsCurrent(context)) {
      _panelRefreshScheduled = true;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        _panelRefreshScheduled = false;
        if (!mounted ||
            !_pendingPanelRefresh ||
            _mutating ||
            _refreshing ||
            _readingStatus ||
            _confirmingBatch ||
            _confirmingIgnore ||
            !WorkspacePanelScope.routeIsCurrent(context)) {
          return;
        }
        _pendingPanelRefresh = false;
        _refresh();
      });
    }
    final source = ref
        .watch(hostConnectionControllerProvider(widget.hostId))
        .asData
        ?.value;
    _changeObserver.bind(
      source,
      widget.workspaceId,
      active: WorkspacePanelScope.watchIsCurrent(context),
    );
    final canDiffArea =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitDiffArea ==
        true;
    final canStage =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitStage ==
        true;
    final canBatch =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitBatch ==
        true;
    final canIntegrate =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitIntegrate ==
        true;
    final canCommitActions =
        canIntegrate &&
        ref
                .watch(hostConnectionControllerProvider(widget.hostId))
                .value
                ?.supportsWorkspaceGitCommitActions ==
            true;
    final canManageBranches =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitBranchManage ==
        true;
    final canStash =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitStash ==
        true;
    final canSync =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitSync ==
        true;
    final canIgnore =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitIgnore ==
        true;
    final canDiscard =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitDiscard ==
        true;
    final canCommit =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitCommit ==
        true;
    final canHistory =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceGitHistory ==
        true;
    final catalog = ref
        .watch(workspaceListControllerProvider(widget.hostId))
        .value;
    final workspace = catalog?.workspaceById(widget.workspaceId);
    final canSwitch =
        catalog?.supportsWorkspaceBranchSwitch == true &&
        workspace != null &&
        !workspace.isArchived &&
        workspace.branch != null &&
        catalog!.projects.any(
          (project) =>
              project.id == workspace.projectId &&
              project.supportsLinkedWorkspaces,
        );
    final embedded = WorkspacePanelScope.maybeOf(context) != null;
    return PopScope(
      canPop: !_mutating && (embedded || !_selecting),
      onPopInvokedWithResult: (didPop, _) {
        if (!embedded && !didPop && _selecting) _exitSelection();
      },
      child: Scaffold(
        appBar: AppBar(
          automaticallyImplyLeading: !embedded,
          leading: _selecting
              ? IconButton(
                  tooltip: mobileText(context, 'Exit selection'),
                  onPressed: _busy ? null : _exitSelection,
                  icon: const Icon(Icons.close),
                )
              : null,
          title: Text(
            _selecting
                ? '${_selected.length} selected'
                : 'Source Control: ${widget.workspaceName}',
            overflow: TextOverflow.ellipsis,
          ),
          actions: <Widget>[
            if (!_selecting &&
                !_busy &&
                source?.supportsWorkingTreeReadingDiff == true)
              MobileWorkingTreeReadingDiffMenu(
                hostId: widget.hostId,
                workspaceId: widget.workspaceId,
                relativePath: null,
                area: null,
              ),
            if (source?.supportsWorkspaceGitHostedReview == true && !_selecting)
              IconButton(
                tooltip: mobileText(context, 'Pull Requests'),
                icon: const Icon(Icons.merge_type),
                onPressed: () => Navigator.of(context).push(
                  MaterialPageRoute<void>(
                    builder: (_) => WorkspaceHostedReviewsScreen(
                      hostId: widget.hostId,
                      workspaceId: widget.workspaceId,
                    ),
                  ),
                ),
              ),
            if (canHistory && !_selecting)
              IconButton(
                tooltip: mobileText(context, 'Commit History'),
                icon: const Icon(Icons.history),
                onPressed: _busy
                    ? null
                    : () async {
                        await Navigator.of(context).push(
                          MaterialPageRoute<void>(
                            builder: (_) => WorkspaceGitHistoryScreen(
                              hostId: widget.hostId,
                              workspaceId: widget.workspaceId,
                              workspaceName: widget.workspaceName,
                            ),
                          ),
                        );
                        if (mounted && canIntegrate) await _refresh();
                      },
              ),
            IconButton(
              tooltip: mobileText(context, 'Refresh Changes'),
              onPressed: _mutating || _refreshing ? null : _refresh,
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        body: SafeArea(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Expanded(
                child: FutureBuilder<MobileWorkspaceGitStatus>(
                  future: _status,
                  builder: (context, snapshot) {
                    final status =
                        source != null && identical(source, _displaySource)
                        ? _displayStatus
                        : null;
                    final fresh =
                        snapshot.connectionState == ConnectionState.done &&
                        !snapshot.hasError &&
                        _statusReady &&
                        status != null;
                    if (status == null &&
                        snapshot.connectionState != ConnectionState.done) {
                      return const Center(child: CircularProgressIndicator());
                    }
                    if (status == null && (snapshot.hasError || !fresh)) {
                      return Center(
                        child: Padding(
                          padding: AleraTokens.contentPadding,
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Text(
                                snapshot.hasError
                                    ? mobileText(
                                        context,
                                        'Cannot read Git status: {error}',
                                        {'error': snapshot.error},
                                      )
                                    : mobileText(
                                        context,
                                        'Host connection changed. Refresh Git status.',
                                      ),
                              ),
                              TextButton.icon(
                                onPressed: _refresh,
                                icon: const Icon(Icons.refresh),
                                label: const MobileText('Retry'),
                              ),
                            ],
                          ),
                        ),
                      );
                    }
                    final projection = _projectionCache.project(status);
                    if (_selectionStage case final stage?) {
                      return _selectionContent(
                        projection,
                        stage: stage,
                        canDiffArea: canDiffArea,
                      );
                    }
                    // Header controls are small and stable; file rows are built
                    // only when the viewport asks for them.
                    final headers = <Widget>[
                      if (!fresh) ...[
                        if (!snapshot.hasError) const LinearProgressIndicator(),
                        Padding(
                          padding: AleraTokens.contentPadding,
                          child: MobileText(
                            _displayIsPreview && !status.recentPreview
                                ? (snapshot.hasError
                                      ? 'Staged preview · Full scan failed. Refresh to enable actions.'
                                      : 'Staged preview · Scanning working tree…')
                                : (snapshot.hasError
                                      ? 'Previous changes · Refresh to enable actions.'
                                      : 'Showing previous changes · Updating…'),
                          ),
                        ),
                      ],
                      if (status.detachedHead)
                        ListTile(
                          leading: const Icon(Icons.commit),
                          title: const MobileText('Detached HEAD'),
                          subtitle: Text(
                            mobileText(context, 'Registered branch: {branch}', {
                              'branch':
                                  workspace?.branch ??
                                  mobileText(context, 'Original branch'),
                            }),
                          ),
                          trailing: status.checkoutSupported
                              ? TextButton(
                                  onPressed: _busy ? null : _restoreCheckout,
                                  child: const MobileText('Restore'),
                                )
                              : null,
                        ),
                      if (!status.detachedHead && workspace?.branch != null)
                        ListTile(
                          leading: const Icon(Icons.account_tree_outlined),
                          title: Text(workspace!.branch!),
                          subtitle: const MobileText('Current branch'),
                          trailing: canSwitch
                              ? TextButton(
                                  onPressed: _busy
                                      ? null
                                      : () => _switchBranch(workspace),
                                  child: const MobileText('Switch'),
                                )
                              : null,
                        ),
                      if (!status.detachedHead &&
                          (canSync ||
                              canStash ||
                              canManageBranches ||
                              canIntegrate))
                        Padding(
                          padding: AleraTokens.contentPadding,
                          child: Wrap(
                            spacing: 8,
                            runSpacing: 8,
                            children: [
                              if (canManageBranches)
                                OutlinedButton.icon(
                                  onPressed: _busy ? null : _openBranches,
                                  icon: const Icon(Icons.account_tree_outlined),
                                  label: const MobileText('Manage branches'),
                                ),
                              if (canCommitActions)
                                OutlinedButton.icon(
                                  onPressed: _busy ? null : _openGitTags,
                                  icon: const Icon(Icons.sell_outlined),
                                  label: const MobileText('Git tags'),
                                ),
                              if (canIntegrate)
                                OutlinedButton.icon(
                                  onPressed: _busy ? null : _openIntegration,
                                  icon: const Icon(Icons.merge_type),
                                  label: const MobileText('Merge / conflicts'),
                                ),
                              if (canSync)
                                OutlinedButton.icon(
                                  onPressed: _busy ? null : _openSync,
                                  icon: const Icon(Icons.sync),
                                  label: const MobileText('Remote Sync'),
                                ),
                              if (canStash)
                                OutlinedButton.icon(
                                  onPressed: _busy ? null : _openStash,
                                  icon: const Icon(Icons.inventory_2_outlined),
                                  label: const MobileText('Git Stash'),
                                ),
                            ],
                          ),
                        ),
                      if (_mutating && !_confirmingIgnore)
                        const LinearProgressIndicator(),
                      if (canCommit && !status.detachedHead)
                        Padding(
                          padding: AleraTokens.contentPadding,
                          child: FilledButton.icon(
                            onPressed:
                                _busy ||
                                    (!status.truncated &&
                                        !status.items.any(
                                          (item) => item.staged,
                                        ))
                                ? null
                                : _openCommit,
                            icon: const Icon(Icons.check),
                            label: const MobileText('Review & Commit Staged'),
                          ),
                        ),
                      if (!canDiffArea && status.items.isNotEmpty)
                        const Padding(
                          padding: AleraTokens.contentPadding,
                          child: MobileText(
                            'This Host shows combined changes. Update it for separate staged and unstaged diffs.',
                          ),
                        ),
                      if (status.truncated)
                        Padding(
                          padding: AleraTokens.contentPadding,
                          child: MobileText(
                            _displayIsPreview && !status.recentPreview
                                ? 'Showing the first 200 index changes.'
                                : 'Showing the first 200 changed files.',
                          ),
                        ),
                      if (_displayIsPreview && status.items.isEmpty)
                        ListTile(
                          leading: const Icon(Icons.info_outline),
                          title: MobileText(
                            status.recentPreview
                                ? 'No changes in previous snapshot'
                                : 'No staged changes in preview',
                          ),
                          subtitle: const MobileText(
                            'Working tree has not been verified.',
                          ),
                        ),
                      if (status.items.isEmpty && fresh)
                        const ListTile(
                          leading: Icon(Icons.check_circle_outline),
                          title: MobileText('Working tree clean'),
                          subtitle: MobileText('No uncommitted changes.'),
                        ),
                    ];
                    final groups = projection.groups;
                    final rowCount = headers.length + projection.rowCount;
                    return RefreshIndicator(
                      onRefresh: () async {
                        if (!_mutating && !_refreshing) await _refresh();
                      },
                      child: ListView.builder(
                        key: PageStorageKey('git-status-${widget.workspaceId}'),
                        physics: const AlwaysScrollableScrollPhysics(),
                        itemCount: rowCount,
                        findChildIndexCallback: (key) {
                          final offset = projection.indexOf(key);
                          return offset == null
                              ? null
                              : headers.length + offset;
                        },
                        itemBuilder: (context, index) {
                          if (index < headers.length) return headers[index];
                          var offset = index - headers.length;
                          for (final group in groups) {
                            if (offset == 0) {
                              return ListTile(
                                title: Text(
                                  mobileText(context, '{group} ({count})', {
                                    'group': mobileText(context, group.title),
                                    'count': group.items.length,
                                  }),
                                  style: Theme.of(context).textTheme.titleSmall,
                                ),
                                trailing: canBatch
                                    ? IconButton(
                                        tooltip: mobileText(
                                          context,
                                          group.stage
                                              ? 'Select changed files'
                                              : 'Select staged files',
                                        ),
                                        icon: const Icon(Icons.checklist),
                                        onPressed: _busy || group.batch.isEmpty
                                            ? null
                                            : () =>
                                                  _beginSelection(group.stage),
                                      )
                                    : null,
                              );
                            }
                            offset--;
                            if (offset < group.items.length) {
                              final item = group.items[offset];
                              return ListTile(
                                key: ValueKey((
                                  group.stage ? 'changes' : 'staged',
                                  item.relativePath,
                                )),
                                leading: Icon(_statusIcon(item.status)),
                                title: Text(
                                  item.relativePath,
                                  maxLines: 2,
                                  overflow: TextOverflow.ellipsis,
                                ),
                                subtitle: Text(
                                  '${mobileText(context, _statusLabel(item.status))} · ${mobileText(context, group.stage ? (item.untracked
                                            ? 'untracked'
                                            : item.unstaged
                                            ? 'unstaged'
                                            : 'changes') : 'staged')}',
                                ),
                                trailing: Row(
                                  mainAxisSize: MainAxisSize.min,
                                  children: [
                                    if (canStage &&
                                        isSelectableGitChange(
                                          item,
                                          group.stage,
                                        ))
                                      IconButton(
                                        key: ValueKey((
                                          group.stage ? 'stage' : 'unstage',
                                          item.relativePath,
                                        )),
                                        tooltip: mobileText(
                                          context,
                                          group.stage
                                              ? 'Stage {path}'
                                              : 'Unstage {path}',
                                          {'path': item.relativePath},
                                        ),
                                        icon: Icon(
                                          group.stage
                                              ? Icons.add
                                              : Icons.remove,
                                        ),
                                        onPressed: _busy
                                            ? null
                                            : () =>
                                                  _setStaged(item, group.stage),
                                      ),
                                    if (group.stage &&
                                        ((canDiscard &&
                                                item.unstaged &&
                                                item.status == 'modified') ||
                                            (canIgnore && _canIgnore(item))))
                                      PopupMenuButton<String>(
                                        tooltip: mobileText(
                                          context,
                                          'Git staging actions',
                                        ),
                                        enabled: !_busy,
                                        onSelected: (action) {
                                          if (action == 'ignore') {
                                            _ignore(item);
                                          } else if (action == 'discard') {
                                            _discard(item);
                                          }
                                        },
                                        itemBuilder: (_) => [
                                          if (canDiscard &&
                                              item.unstaged &&
                                              item.status == 'modified')
                                            const PopupMenuItem(
                                              value: 'discard',
                                              child: MobileText(
                                                'Discard unstaged changes',
                                              ),
                                            ),
                                          if (canIgnore && _canIgnore(item))
                                            const PopupMenuItem(
                                              value: 'ignore',
                                              child: MobileText(
                                                'Add to .gitignore',
                                              ),
                                            ),
                                        ],
                                      ),
                                  ],
                                ),
                                onLongPress:
                                    canBatch &&
                                        !_busy &&
                                        isSelectableGitChange(item, group.stage)
                                    ? () => _beginSelection(group.stage, item)
                                    : null,
                                onTap: _busy
                                    ? null
                                    : () => _openFile(
                                        item,
                                        stagedGroup: !group.stage,
                                        scoped: canDiffArea,
                                      ),
                              );
                            }
                            offset -= group.items.length;
                          }
                          return null;
                        },
                      ),
                    );
                  },
                ),
              ),
              if (_selecting)
                SafeArea(
                  top: false,
                  child: Padding(
                    padding: const EdgeInsets.fromLTRB(12, 8, 12, 12),
                    child: _mutating
                        ? Column(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              const LinearProgressIndicator(),
                              const SizedBox(height: 8),
                              Text(
                                _selectionStage == true
                                    ? 'Staging selected files…'
                                    : 'Unstaging selected files…',
                              ),
                            ],
                          )
                        : FilledButton.icon(
                            icon: Icon(
                              _selectionStage == true
                                  ? Icons.add
                                  : Icons.remove,
                            ),
                            label: Text(
                              mobileText(
                                context,
                                _selectionStage == true
                                    ? 'Stage {count} selected'
                                    : 'Unstage {count} selected',
                                {'count': _selected.length},
                              ),
                            ),
                            onPressed: _busy || !canBatch || _selected.isEmpty
                                ? null
                                : () => _setBatch(
                                    _selected.values.toList(growable: false),
                                    _selectionStage!,
                                  ),
                          ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

IconData _statusIcon(String status) => switch (status) {
  'added' => Icons.add_circle_outline,
  'deleted' => Icons.remove_circle_outline,
  'conflict' => Icons.warning_amber_outlined,
  'renamed' => Icons.drive_file_rename_outline,
  _ => Icons.edit_note,
};

String _statusLabel(String status) => switch (status) {
  'added' => 'Added or untracked',
  'deleted' => 'Deleted',
  'conflict' => 'Merge conflict',
  'renamed' => 'Renamed',
  _ => 'Modified',
};
