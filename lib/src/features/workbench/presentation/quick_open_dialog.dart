import 'dart:async';
import 'dart:io';

import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/design_system/forms/alera_checkbox.dart';
import 'package:alera/src/design_system/forms/alera_search_focus.dart';
import 'package:alera/src/design_system/forms/alera_text_field.dart';
import 'package:alera/src/design_system/icons/alera_file_icon.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/design_system/typography/alera_search_highlighted_text.dart';
import 'package:alera/src/design_system/layout/alera_dialog.dart';
import 'package:alera/src/features/external_editor/application/external_editor_providers.dart';
import 'package:alera/src/features/external_editor/domain/external_editor_launcher.dart';
import 'package:alera/src/features/external_editor/domain/external_editor_spec.dart';
import 'package:alera/src/features/keyboard/application/keybinding_resolver.dart';
import 'package:alera/src/features/keyboard/domain/key_chord.dart';
import 'package:alera/src/features/keyboard/domain/keyboard_action.dart';
import 'package:alera/src/features/workbench/application/quick_open_path_check.dart';
import 'package:alera/src/features/workbench/application/workspace_file_open_coordinator_provider.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/application/workspace_explorer_watch_refresh_queue.dart';
import 'package:alera/src/features/workbench/application/workspace_search_file_watcher.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_relative_path.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/presentation/terminal_path_drop.dart';
import 'package:alera/src/features/workbench/presentation/workspace_explorer.dart';
import 'package:alera/src/features/workbench/presentation/workspace_git_file_compare.dart';
import 'package:alera/src/rust/api/workspace_files.dart' as native;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path/path.dart' as p;

part 'quick_open_dialog_context_actions.dart';

const _quickOpenResultLimit = 50;
const _quickOpenDialogWidth = 720.0;
const _quickOpenDialogHeight = 620.0;

class const QuickOpenDialog({super.key}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<QuickOpenDialog> createState() => _QuickOpenDialogState();
}

class _QuickOpenDialogState extends ConsumerState<QuickOpenDialog> {
  late final TextEditingController _queryController;
  late final FocusNode _queryFocusNode;
  late final WorkspaceFileService _workspaceFiles;
  late final WorkspaceSearchFileWatcher _liveWatcher;
  late final QuickOpenPathCheck _pathCheck;
  late final _watchRefreshQueue = WorkspaceExplorerWatchRefreshQueue(
    refresh: _refreshWatchedIndex,
  );
  late final _deferredWatchRefreshQueue = WorkspaceExplorerWatchRefreshQueue(
    refresh: _refreshWatchedIndex,
    debounce: const Duration(seconds: 2),
    maxWait: const Duration(seconds: 5),
  );

  String? _workspaceId;
  String? _workspacePath;
  List<native.WorkspaceQuickOpenMatch> _matches =
      const <native.WorkspaceQuickOpenMatch>[];
  bool _loading = true;
  Object? _loadError;
  int _selectedIndex = 0;
  int _workspaceGeneration = 0;
  int _searchGeneration = 0;
  final Map<String, GlobalKey> _rowKeys = <String, GlobalKey>{};
  final ScrollController _resultsScrollController = ScrollController();
  final Set<String> _contextSelectedPaths = <String>{};
  String? _contextSelectionAnchor;
  _QuickOpenContextClipboard? _contextClipboard;
  ExternalEditorKind? _pickedExternalEditorKind;
  StreamSubscription<String>? _indexRefreshSubscription;
  String _previousQuery = '';

  // The actions extension delegates protected setState to the State owner.
  void _updateContextSelection(VoidCallback update) => setState(update);

  @override
  void initState() {
    super.initState();
    _queryController = TextEditingController();
    _queryFocusNode = FocusNode();
    _workspaceFiles = ref.read(workspaceFileServiceProvider);
    _pathCheck = QuickOpenPathCheck(
      entityType: (path) =>
          ref.read(workspaceFolderOpenerProvider).entityType(path),
      onChanged: () => setState(() {}),
      onOpen: (path) => unawaited(_openOutsideAlera(path)),
    );
    _liveWatcher = WorkspaceSearchFileWatcher(
      files: _workspaceFiles,
      onChanged: (path) {
        if (mounted && _workspacePath == path) {
          _deferredWatchRefreshQueue.clear();
          _watchRefreshQueue.enqueue(const ['full'], immediate: true);
        }
      },
      onAttached: (path) {
        if (mounted && _workspacePath == path) {
          _workspaceFiles.reconcileQuickOpenOnWatchAttach(path);
        }
      },
      onBatch: _handleWatchBatch,
    );
    _indexRefreshSubscription = _workspaceFiles.quickOpenRefreshes.listen(
      _handleQuickOpenIndexRefreshed,
    );
    ref.listenManual(
      workbenchControllerProvider.select(
        (state) => (
          state.activeWorkspace?.id,
          state.activeWorkspace?.path,
          state.activeWorkspace?.hostId,
          state.activeWorkspace?.projectId,
          state.activeWorkspace?.instanceId,
          state.activeWorkspace?.createdAt,
          state.activeWorkspace?.branch,
        ),
      ),
      (previous, next) {
        if (previous != next) {
          unawaited(_reloadWorkspace());
        }
      },
      fireImmediately: true,
    );
  }

  @override
  void dispose() {
    _workspaceGeneration++;
    _searchGeneration++;
    _liveWatcher.dispose();
    _pathCheck.dispose();
    _watchRefreshQueue.dispose();
    _deferredWatchRefreshQueue.dispose();
    _queryController.dispose();
    unawaited(_indexRefreshSubscription?.cancel());
    _queryFocusNode.dispose();
    _resultsScrollController.dispose();
    super.dispose();
  }

  Future<void> _reloadWorkspace() async {
    final workspace = ref.read(workbenchControllerProvider).activeWorkspace;
    final workspaceId = workspace?.id;
    final generation = ++_workspaceGeneration;
    ++_searchGeneration;
    final workspaceChanged =
        _workspaceId != workspaceId || _workspacePath != workspace?.path;
    _workspaceId = workspaceId;
    _workspacePath = workspace?.path;
    _watchRefreshQueue.clear();
    _deferredWatchRefreshQueue.clear();
    _liveWatcher.watch(_workspacePath);
    if (workspaceChanged) {
      _queryController.clear();
      _contextSelectedPaths.clear();
      _contextSelectionAnchor = null;
      _contextClipboard = null;
      _previousQuery = '';
    }
    if (!mounted) {
      return;
    }
    final isPath = _pathCheck.update(_queryController.text);
    final includeGitignored = ref
        .read(workbenchControllerProvider)
        .viewPrefs
        .quickOpenIncludeGitignored;
    final excludedDirectories = _excludedDirectories();
    final cached = workspace == null || isPath
        ? null
        : _workspaceFiles.peekQuickOpenMatches(
            workspacePath: workspace.path,
            excludedDirectories: excludedDirectories,
            query: _queryController.text,
            includeGitignored: includeGitignored,
            limit: _quickOpenResultLimit,
          );
    _resetResultsScroll();
    setState(() {
      _matches = cached ?? const <native.WorkspaceQuickOpenMatch>[];
      _selectedIndex = 0;
      _loadError = null;
      _loading = workspace != null && !isPath && cached == null;
      _rowKeys.clear();
    });
    if (workspace == null || isPath) {
      return;
    }
    final searchGeneration = ++_searchGeneration;
    await _searchWorkspace(
      workspacePath: workspace.path,
      excludedDirectories: excludedDirectories,
      workspaceGeneration: generation,
      searchGeneration: searchGeneration,
      query: _queryController.text,
      includeGitignored: includeGitignored,
    );
  }

  Future<void> _searchWorkspace({
    required String workspacePath,
    required List<String> excludedDirectories,
    required int workspaceGeneration,
    required int searchGeneration,
    required String query,
    required bool includeGitignored,
    bool preserveSelection = false,
  }) async {
    try {
      final matches = await _workspaceFiles.searchQuickOpenCached(
        workspacePath: workspacePath,
        excludedDirectories: excludedDirectories,
        query: query,
        includeGitignored: includeGitignored,
        limit: _quickOpenResultLimit,
      );
      if (!_isCurrentSearch(workspaceGeneration, searchGeneration)) {
        return;
      }
      setState(() {
        _replaceMatches(matches, preserveSelection: preserveSelection);
        _loading = false;
        _loadError = null;
      });
    } catch (error) {
      if (!_isCurrentSearch(workspaceGeneration, searchGeneration)) {
        return;
      }
      setState(() {
        // Preserve cached results when a background refresh fails.
        _loadError = _matches.isEmpty ? error : null;
        _loading = false;
      });
    }
  }

  String _errorDescription(Object error) {
    if (error is native.WorkspaceFileError) {
      return error.context.trim().isNotEmpty ? error.context : error.kind.name;
    }
    return error.toString();
  }

  bool _isCurrentSearch(int workspaceGeneration, int searchGeneration) {
    return mounted &&
        workspaceGeneration == _workspaceGeneration &&
        searchGeneration == _searchGeneration;
  }

  List<String> _excludedDirectories() =>
      ref.read(settingsControllerProvider).editor.quickOpenExcludedDirectories;

  void _handleWatchBatch(
    String workspacePath,
    native.WorkspaceExplorerWatchBatch batch,
  ) {
    if (!mounted || workspacePath != _workspacePath) return;
    switch (workspaceExplorerWatchSearchRefresh(
      changedRelativePaths: batch.changedRelativePaths,
      deferredQuickOpenPaths: batch.deferredQuickOpenPaths,
      excludedDirectories: _excludedDirectories(),
    )) {
      case WorkspaceExplorerWatchSearchRefresh.full:
        _deferredWatchRefreshQueue.clear();
        _watchRefreshQueue.enqueue(const ['full']);
      case WorkspaceExplorerWatchSearchRefresh.incremental:
        _deferredWatchRefreshQueue.clear();
        _watchRefreshQueue.enqueue(const ['index']);
      case WorkspaceExplorerWatchSearchRefresh.deferred:
        _deferredWatchRefreshQueue.enqueue(const ['index']);
      case WorkspaceExplorerWatchSearchRefresh.none:
        break;
    }
  }

  Future<void> _refreshWatchedIndex(List<String> requests) async {
    final path = _workspacePath;
    if (!mounted || path == null) return;
    _deferredWatchRefreshQueue.clear();
    _workspaceFiles.scheduleQuickOpenRefresh(
      workspacePath: path,
      debounce: Duration.zero,
      allowIncremental: !requests.contains('full'),
    );
  }

  void _replaceMatches(
    List<native.WorkspaceQuickOpenMatch> matches, {
    required bool preserveSelection,
  }) {
    final previousPath =
        preserveSelection &&
            _selectedIndex >= 0 &&
            _selectedIndex < _matches.length
        ? _matches[_selectedIndex].relativePath
        : null;
    final previousIndex = _selectedIndex;
    _matches = matches;
    final paths = matches.map((match) => match.relativePath).toSet();
    _contextSelectedPaths.removeWhere((path) => !paths.contains(path));
    if (!paths.contains(_contextSelectionAnchor)) {
      _contextSelectionAnchor = null;
    }
    _rowKeys.removeWhere((path, _) => !paths.contains(path));
    final index = previousPath == null
        ? -1
        : matches.indexWhere((match) => match.relativePath == previousPath);
    _selectedIndex = index >= 0
        ? index
        : preserveSelection && matches.isNotEmpty
        ? previousIndex.clamp(0, matches.length - 1)
        : 0;
  }

  void _updateQuery(String query, {bool preserveResults = false}) {
    preserveResults = preserveResults && _previousQuery == query;
    if (_previousQuery != query) {
      _previousQuery = query;
      _contextSelectedPaths.clear();
      _contextSelectionAnchor = null;
    }
    final workspace = ref.read(workbenchControllerProvider).activeWorkspace;
    final workspaceGeneration = _workspaceGeneration;
    final searchGeneration = ++_searchGeneration;
    if (_pathCheck.update(query)) {
      setState(() {
        _replaceMatches(
          const <native.WorkspaceQuickOpenMatch>[],
          preserveSelection: false,
        );
        _loadError = null;
        _loading = false;
      });
      return;
    }
    final includeGitignored = ref
        .read(workbenchControllerProvider)
        .viewPrefs
        .quickOpenIncludeGitignored;
    final excludedDirectories = _excludedDirectories();
    final cached = workspace == null
        ? null
        : _workspaceFiles.peekQuickOpenMatches(
            workspacePath: workspace.path,
            excludedDirectories: excludedDirectories,
            query: query,
            includeGitignored: includeGitignored,
            limit: _quickOpenResultLimit,
          );
    if (!preserveResults) _resetResultsScroll();
    setState(() {
      if (cached != null || !preserveResults) {
        _replaceMatches(
          cached ?? const <native.WorkspaceQuickOpenMatch>[],
          preserveSelection: preserveResults,
        );
      }
      _loadError = null;
      _loading = workspace != null && cached == null;
    });
    if (workspace != null) {
      unawaited(
        _searchWorkspace(
          workspacePath: workspace.path,
          excludedDirectories: excludedDirectories,
          workspaceGeneration: workspaceGeneration,
          searchGeneration: searchGeneration,
          query: query,
          includeGitignored: includeGitignored,
          preserveSelection: preserveResults,
        ),
      );
    }
  }

  void _setIncludeGitignored(bool include) {
    final prefs = ref.read(workbenchControllerProvider).viewPrefs;
    if (prefs.quickOpenIncludeGitignored == include) {
      return;
    }
    ref
        .read(workbenchControllerProvider.notifier)
        .setQuickOpenIncludeGitignored(include);
    _updateQuery(_queryController.text);
  }

  void _resetResultsScroll() {
    if (_resultsScrollController.hasClients) {
      _resultsScrollController.jumpTo(0);
    }
  }

  void _moveSelection(int delta) {
    if (_matches.isEmpty) {
      return;
    }
    setState(() {
      _selectedIndex = (_selectedIndex + delta) % _matches.length;
      if (_selectedIndex < 0) {
        _selectedIndex += _matches.length;
      }
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || _matches.isEmpty) {
        return;
      }
      final rowContext =
          _rowKeys[_matches[_selectedIndex].relativePath]?.currentContext;
      if (rowContext != null) {
        Scrollable.ensureVisible(
          rowContext,
          alignment: 0.5,
          duration: AleraTokens.durationFast,
        );
      } else if (_resultsScrollController.hasClients) {
        final position = _resultsScrollController.position;
        // Results grow to fit wrapped filenames, so row offsets vary.
        final fraction = _matches.length == 1
            ? 0.0
            : _selectedIndex / (_matches.length - 1);
        final target = position.maxScrollExtent * fraction;
        if (target != position.pixels) {
          _resultsScrollController.animateTo(
            target,
            duration: AleraTokens.durationFast,
            curve: Curves.easeOut,
          );
        }
      }
    });
  }

  /// The dialog closes first, so a slow program start does not hold it open.
  Future<void> _openOutsideAlera(String path) async {
    final opener = ref.read(workspaceFolderOpenerProvider);
    final navigator = Navigator.of(context);
    navigator.pop();
    final result = await opener.openWithDefaultApplication(path);
    if (!result.ok && navigator.mounted) {
      AleraToast.show(
        navigator.context,
        message: 'Could not open item with the default application.',
        tone: AleraToastTone.error,
      );
    }
  }

  void _openSelected() {
    if (_pathCheck.path != null) {
      _pathCheck.accept();
      return;
    }
    final workspace = ref.read(workbenchControllerProvider).activeWorkspace;
    if (workspace == null || _matches.isEmpty) {
      return;
    }
    _openFile(_matches[_selectedIndex].relativePath);
  }

  void _openFile(
    String relativePath, {
    bool forceAlera = false,
    bool beside = false,
  }) {
    final workspace = ref.read(workbenchControllerProvider).activeWorkspace;
    if (workspace == null) return;
    // Queue Explorer reveal before closing; a later-mounted tab may consume it.
    ref
        .read(workbenchControllerProvider.notifier)
        .revealInExplorer(workspace: workspace, relativePath: relativePath);
    Navigator.of(context).pop();
    if (beside) {
      unawaited(
        ref
            .read(workbenchControllerProvider.notifier)
            .openFileTabBeside(
              workspace: workspace,
              relativePath: relativePath,
              preview: true,
            ),
      );
      return;
    }
    if (forceAlera) {
      unawaited(
        ref
            .read(workbenchControllerProvider.notifier)
            .openFileTab(
              workspace: workspace,
              relativePath: relativePath,
              preview: false,
            ),
      );
      return;
    }
    unawaited(
      ref
          .read(workspaceFileOpenCoordinatorProvider)
          .open<WorkspaceTabRecord>(
            workspace: workspace,
            relativePath: relativePath,
            openInAlera:
                ({
                  required workspace,
                  required relativePath,
                  required preview,
                }) => ref
                    .read(workbenchControllerProvider.notifier)
                    .openFileTab(
                      workspace: workspace,
                      relativePath: relativePath,
                      preview: preview,
                    ),
          ),
    );
  }

  bool _besideModifierPressed() =>
      isOpenBesideModifierPressed(Theme.of(context).platform);

  KeyEventResult _handleKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent) {
      return KeyEventResult.ignored;
    }
    final action =
        KeybindingResolver(
          settings: ref.read(settingsControllerProvider).keyboard,
        ).resolveAction(
          event,
          KeyModifierState.fromKeyboard(HardwareKeyboard.instance),
        );
    if (action?.id == KeyboardActionId.openQuickOpen) {
      _focusQuery();
      return KeyEventResult.handled;
    }
    switch (event.logicalKey) {
      case LogicalKeyboardKey.escape:
        Navigator.of(context).pop();
        return KeyEventResult.handled;
      case LogicalKeyboardKey.arrowDown:
        _moveSelection(1);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.arrowUp:
        _moveSelection(-1);
        return KeyEventResult.handled;
      case LogicalKeyboardKey.enter:
        _openSelected();
        return KeyEventResult.handled;
      default:
        return KeyEventResult.ignored;
    }
  }

  void _focusQuery() {
    aleraFocusSearchInput(
      focusNode: _queryFocusNode,
      controller: _queryController,
      canFocus: () => mounted && (ModalRoute.of(context)?.isCurrent ?? true),
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final workspace = ref.watch(
      workbenchControllerProvider.select((state) => state.activeWorkspace),
    );
    final includeGitignored = ref.watch(
      workbenchControllerProvider.select(
        (state) => state.viewPrefs.quickOpenIncludeGitignored,
      ),
    );
    final externalEditor = ref.watch(resolvedExternalEditorProvider).value;
    final installedExternalEditors =
        ref.watch(installedExternalEditorsProvider).value ??
        const <ExternalEditorSpec>[];
    return Focus(
      onKeyEvent: _handleKey,
      child: AleraDialog(
        maxWidth: _quickOpenDialogWidth,
        maxHeight: _quickOpenDialogHeight,
        child: SizedBox(
          width: _quickOpenDialogWidth,
          height: _quickOpenDialogHeight,
          child: Padding(
            padding: const EdgeInsets.all(AleraTokens.space20),
            child: Column(
              crossAxisAlignment: .stretch,
              children: <Widget>[
                Row(
                  children: <Widget>[
                    Text(
                      context.tr('Quick Open'),
                      style: theme.textTheme.titleMedium,
                    ),
                    const SizedBox(width: AleraTokens.space12),
                    if (workspace != null)
                      Expanded(
                        child: Text(
                          workspace.name,
                          maxLines: 1,
                          overflow: .ellipsis,
                          style: theme.textTheme.bodySmall?.copyWith(
                            color: AleraTokens.foregroundMuted,
                          ),
                        ),
                      ),
                  ],
                ),
                const SizedBox(height: AleraTokens.space16),
                AleraTextField(
                  key: const ValueKey<String>('quick-open-query-input'),
                  controller: _queryController,
                  focusNode: _queryFocusNode,
                  autofocus: true,
                  hintText: 'Search workspace files',
                  prefixIcon: AleraIcons.search,
                  onChanged: _updateQuery,
                  onSubmitted: (_) => _openSelected(),
                ),
                const SizedBox(height: AleraTokens.space8),
                Align(
                  alignment: Alignment.centerLeft,
                  child: AleraCheckbox(
                    value: includeGitignored,
                    onChanged: _setIncludeGitignored,
                    enabled: workspace != null,
                    label: context.tr('Include Git-ignored files'),
                  ),
                ),
                const SizedBox(height: AleraTokens.space12),
                Expanded(
                  child: _buildResults(
                    theme,
                    externalEditor: externalEditor,
                    installedExternalEditors: installedExternalEditors,
                  ),
                ),
                const Divider(height: AleraTokens.space20),
                Text(
                  context.tr(
                    'Use Up and Down to navigate, Enter to open, or Escape to close.',
                  ),
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: AleraTokens.foregroundFaint,
                  ),
                ),
                Text(
                  '${theme.platform == TargetPlatform.macOS ? 'Cmd+Option' : 'Ctrl+Alt'}+Click: ${context.tr('Open in Other Pane')}',
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: AleraTokens.foregroundFaint,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildPathResult(ThemeData theme, String path) {
    final isFolder = _pathCheck.status == .folder;
    if (!isFolder && _pathCheck.status != .file) {
      return Center(
        child: Text(
          context.tr(
            _pathCheck.status == .missing
                ? 'Path not found.'
                : 'Checking path...',
          ),
          style: theme.textTheme.bodyMedium?.copyWith(
            color: AleraTokens.foregroundMuted,
          ),
        ),
      );
    }
    return Align(
      alignment: Alignment.topCenter,
      child: Material(
        key: const ValueKey<String>('quick-open-path-result'),
        color: AleraTokens.accentSubtle,
        child: InkWell(
          onTap: _pathCheck.accept,
          child: Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space12,
              vertical: AleraTokens.space8,
            ),
            child: Row(
              children: <Widget>[
                AleraFileIcon(
                  pathOrName: path,
                  kind: isFolder ? .folder : .file,
                  size: AleraTokens.space16,
                ),
                const SizedBox(width: AleraTokens.space12),
                Expanded(
                  child: Column(
                    mainAxisSize: .min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Text(
                        context.tr(
                          isFolder ? 'Open Folder' : 'Open with Default App',
                        ),
                        style: theme.textTheme.bodyMedium?.copyWith(
                          fontWeight: FontWeight.w600,
                        ),
                      ),
                      const SizedBox(height: AleraTokens.space2),
                      Text(
                        path,
                        maxLines: 2,
                        overflow: .ellipsis,
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: AleraTokens.foregroundMuted,
                        ),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildResults(
    ThemeData theme, {
    required ExternalEditorSpec? externalEditor,
    required List<ExternalEditorSpec> installedExternalEditors,
  }) {
    if (_pathCheck.path case final path?) {
      return _buildPathResult(theme, path);
    }
    if (_loading && _matches.isEmpty) {
      return Center(
        child: Column(
          mainAxisSize: .min,
          children: <Widget>[
            const CircularProgressIndicator(),
            const SizedBox(height: AleraTokens.space12),
            Text(context.tr('Loading workspace files...')),
          ],
        ),
      );
    }
    if (_loadError != null) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(AleraTokens.space16),
          child: Column(
            mainAxisSize: .min,
            children: <Widget>[
              Icon(AleraIcons.error, color: AleraTokens.error),
              const SizedBox(height: AleraTokens.space8),
              Text(
                context.tr('Could not load workspace files.'),
                style: theme.textTheme.bodyMedium,
                textAlign: .center,
              ),
              const SizedBox(height: AleraTokens.space4),
              Text(
                _errorDescription(_loadError!),
                maxLines: 3,
                overflow: .ellipsis,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: AleraTokens.foregroundMuted,
                ),
                textAlign: .center,
              ),
              const SizedBox(height: AleraTokens.space12),
              TextButton(
                onPressed: () => unawaited(_reloadWorkspace()),
                child: Text(context.tr('Retry')),
              ),
            ],
          ),
        ),
      );
    }
    if (_matches.isEmpty) {
      final query = _queryController.text.trim();
      return Center(
        child: Text(
          query.isEmpty
              ? context.tr('No files are available in this workspace.')
              : '${context.tr('No files match')} "$query".',
          style: theme.textTheme.bodyMedium?.copyWith(
            color: AleraTokens.foregroundMuted,
          ),
          textAlign: .center,
        ),
      );
    }
    return ListView.builder(
      key: const ValueKey<String>('quick-open-results'),
      controller: _resultsScrollController,
      padding: EdgeInsets.zero,
      itemCount: _matches.length,
      itemBuilder: (context, index) {
        final match = _matches[index];
        final relativePath = match.relativePath.replaceAll('\\', '/');
        final fileName = p.posix.basename(relativePath);
        final directory = p.posix.dirname(relativePath);
        final selected = index == _selectedIndex;
        final rowKey = _rowKeys.putIfAbsent(
          match.relativePath,
          () => GlobalKey(),
        );
        final row = Tooltip(
          message: match.relativePath,
          child: Material(
            key: rowKey,
            color:
                selected || _contextSelectedPaths.contains(match.relativePath)
                ? AleraTokens.accentSubtle
                : null,
            child: InkWell(
              onTap: () {
                if (_besideModifierPressed()) {
                  _openFile(match.relativePath, beside: true);
                  return;
                }
                if (_handleQuickOpenModifiedSelection(index)) return;
                setState(() {
                  _selectedIndex = index;
                  _contextSelectedPaths
                    ..clear()
                    ..add(match.relativePath);
                  _contextSelectionAnchor = match.relativePath;
                });
                _openSelected();
              },
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space12,
                  vertical: AleraTokens.space4,
                ),
                child: Row(
                  children: <Widget>[
                    AleraFileIcon(
                      pathOrName: match.relativePath,
                      kind: .file,
                      size: AleraTokens.space16,
                    ),
                    const SizedBox(width: AleraTokens.space12),
                    Expanded(
                      child: Column(
                        mainAxisAlignment: MainAxisAlignment.center,
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: <Widget>[
                          AleraSearchHighlightedText(
                            text: fileName,
                            query: _queryController.text,
                            fuzzy: true,
                            maxLines: 2,
                            overflow: .ellipsis,
                            style: theme.textTheme.bodyMedium?.copyWith(
                              fontWeight: FontWeight.w600,
                            ),
                          ),
                          if (directory != '.') ...<Widget>[
                            const SizedBox(height: AleraTokens.space2),
                            AleraSearchHighlightedText(
                              text: relativePath,
                              query: _queryController.text,
                              fuzzy: true,
                              maxLines: 1,
                              overflow: .ellipsis,
                              style: theme.textTheme.bodySmall?.copyWith(
                                color: AleraTokens.foregroundMuted,
                              ),
                            ),
                          ],
                        ],
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        );
        return WorkspaceFileSearchResultContextMenu(
          fileManagerLabel: ref
              .read(workspaceFolderOpenerProvider)
              .fileManagerLabel,
          externalEditor: externalEditor,
          installedExternalEditors: installedExternalEditors,
          onExternalEditorPicked: (kind) => _pickedExternalEditorKind = kind,
          onMenuOpening: () => _selectQuickOpenContextTarget(index),
          onAction: (menuContext, action) => _handleQuickOpenContextAction(
            menuContext,
            match.relativePath,
            action,
          ),
          child: ConstrainedBox(
            constraints: const BoxConstraints(minHeight: AleraTokens.space48),
            child: row,
          ),
        );
      },
    );
  }
}
