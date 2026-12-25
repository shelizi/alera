import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/layout/workspace_panel_scope.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_browse_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_change_observer.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename_search.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename_cursor_search.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_duplicate.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_workspace_search_history_repository.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_workspace_directory_places_repository.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_file_size_label.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_directory_places_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_directory_view_sheet.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_thumbnail_loader.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_details_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_host_image_preview_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_image_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_media_preview.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_file_export.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_export_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_upload_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_zip_preview_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_zip_create_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/desktop_file_navigation_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_nested_git_scope_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_media_preview_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_diff_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_file_history_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_file_compare_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_file_latest_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_blame_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_directory_breadcrumb.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_create_folder_dialog.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_content_search_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_create_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_trash_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

part 'workspace_directory_batch.dart';
part 'workspace_directory_rename_batch.dart';

enum _ExplorerAction {
  open,
  exportFile,
  exportZip,
  createZip,
  details,
  copyPath,
  copyAbsolutePath,
  desktopNavigation,
  nestedGitScope,
  copyFile,
  copyRegularFile,
  duplicateRegularFile,
  cutFile,
  cutRegularFile,
  cutFolder,
  renameFolder,
  copyFolder,
  duplicateFolder,
  createHere,
  edit,
  diff,
  history,
  compareBranch,
  compareLatest,
  blame,
  rename,
  regularRename,
  move,
  duplicate,
  recovery,
  nativeRecovery,
  select,
}

enum _DirectoryAction {
  createFolder,
  createText,
  upload,
  select,
  hidden,
  refresh,
  recovery,
  close,
}

// A single route-local clipboard, shared by legacy text and regular-file cut.
abstract class _ExplorerClipboard {
  MobileRuntimeClient get source;
  String get relativePath;
  bool get cut;
  bool canPasteInto(String directory);
}

class _FolderSelection implements _ExplorerClipboard {
  const _FolderSelection(this.source, this.selection, {required this.cut});
  @override
  final MobileRuntimeClient source;
  final MobileWorkspaceDirectoryRelocationReview selection;
  @override
  String get relativePath => selection.relativePath;
  @override
  final bool cut;

  @override
  bool canPasteInto(String directory) {
    if (cut ? !source.supportsWorkspaceDirectoryRelocate : !source.supportsWorkspaceDirectoryCopy) {
      return false;
    }
    final original = relativePath.toLowerCase();
    final parent = directory.toLowerCase();
    if (parent == original || parent.startsWith('$original/')) return false;
    if (!cut) return true;
    try {
      workspaceCopyPath(relativePath, directory, relativePath.split('/').last);
      return true;
    } on ArgumentError {
      return false;
    }
  }
}


class _RegularCut implements _ExplorerClipboard {
  const _RegularCut(this.source, this.selection);
  @override
  final MobileRuntimeClient source;
  final MobileWorkspaceRegularMoveSource selection;
  @override
  String get relativePath => selection.relativePath;
  @override
  bool get cut => true;

  @override
  bool canPasteInto(String directory) {
    if (!source.supportsWorkspaceRegularMove) return false;
    try {
      final destination = workspaceCopyPath(
        relativePath, directory, relativePath.split('/').last,
      );
      return destination.toLowerCase() != relativePath.toLowerCase();
    } on ArgumentError {
      return false;
    }
  }
}

class _RegularCopy implements _ExplorerClipboard {
  const _RegularCopy(this.source, this.selection);
  @override
  final MobileRuntimeClient source;
  final MobileWorkspaceRegularMoveSource selection;
  @override
  String get relativePath => selection.relativePath;
  @override
  bool get cut => false;
  @override
  bool canPasteInto(String directory) => source.supportsWorkspaceRegularCopy;
}

class _CopiedWorkspaceText implements _ExplorerClipboard {
  const _CopiedWorkspaceText(this.source, this.preview, {required this.cut});
  @override
  final MobileRuntimeClient source;
  final MobileWorkspaceTextPreview preview;
  @override
  final bool cut;
  @override
  String get relativePath => preview.relativePath;

  @override
  bool canPasteInto(String directory) {
    if (!cut) return source.supportsWorkspaceTextCreate;
    if (!source.supportsWorkspaceTextMove) return false;
    try {
      workspaceCopyPath(
        preview.relativePath,
        directory,
        preview.relativePath.split('/').last,
      );
      return true;
    } on ArgumentError {
      return false;
    }
  }
}

/// Runtime-backed directory navigation. The server scans a single directory,
/// pages at 100 entries and never follows symlinks into another worktree.
class WorkspaceDirectoryBrowserScreen extends ConsumerStatefulWidget {
  const WorkspaceDirectoryBrowserScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.workspaceName,
    this.refreshRevision = 0,
  });

  final String hostId;
  final String workspaceId;
  final String workspaceName;
  final int refreshRevision;

  @override
  ConsumerState<WorkspaceDirectoryBrowserScreen> createState() =>
      _WorkspaceDirectoryBrowserScreenState();
}

class _WorkspaceDirectoryBrowserScreenState
    extends ConsumerState<WorkspaceDirectoryBrowserScreen> {
  static final Logger _logger = Logger('MobileDirectoryBrowser');
  List<MobileWorkspaceDirectoryEntry> _items = [];
  late final MobileWorkspaceBrowseCache _cache;
  late final LocalWorkspaceDirectoryPlacesRepository _placesRepository;
  WorkspaceDirectoryPlaces _places = WorkspaceDirectoryPlaces();
  MobileWorkspaceDirectoryView _view = const MobileWorkspaceDirectoryView();
  final _nameFilter = TextEditingController();
  Timer? _nameFilterTimer;
  bool _nameFilterPending = false;
  bool _searchPageLoading = false;
  String _searchQuery = '';
  MobileWorkspaceFilenameSearch? _filenameSearch;
  MobileWorkspaceFilenameCursorSearch? _remoteFilenameSearch;
  List<MobileWorkspaceDirectoryEntry> _filenamePreview = const [];
  bool get _projectSearchActive => _searchQuery.isNotEmpty;
  MobileFilenameScope get _filenameScope =>
      (widget.hostId, widget.workspaceId, _showHidden);

  List<MobileWorkspaceDirectoryEntry> _cachedFilenames(
    String query, MobileRuntimeClient? source,
  ) => source == null || !_validFilenameQuery(query)
      ? const []
      : _cache.filenames.preview(_filenameScope, source, query);

  void _invalidateFilenameCache() {
    _cache.filenames.invalidateWorkspace(widget.hostId, widget.workspaceId);
    _filenamePreview = const [];
  }

  bool get _nearPageEnd =>
      _scroll.hasClients &&
      ((_projectSearchActive && _items.isEmpty) ||
          _scroll.position.extentAfter <= AleraTokens.minTapTarget * 6);

  bool _validFilenameQuery(String query) =>
      utf8.encode(query).length <= 256 &&
      !RegExp(r'[\x00-\x1f\x7f-\x9f/\\]').hasMatch(query);

  void _dropFilenameSearch() {
    final remote = _remoteFilenameSearch;
    _remoteFilenameSearch = null;
    _filenameSearch = null;
    if (remote != null) unawaited(remote.close());
  }

  void _clearProjectSearch() {
    _nameFilterTimer?.cancel();
    _nameFilterPending = false;
    _searchPageLoading = false;
    _searchQuery = '';
    _dropFilenameSearch();
    _filenamePreview = const [];
    _nameFilter.clear();
  }

  void _changeNameFilter(String name) {
    if (_copyBusy || _pasteDialogOpen || _showingActions || _selecting ||
        name == _searchQuery) {
      return;
    }
    _saveScroll();
    _nameFilterTimer?.cancel();
    _generation++;
    _thumbnails?.dispose();
    _thumbnails = null;
    final source = _currentSource();
    final preview = _cachedFilenames(name, source);
    setState(() {
      _searchQuery = name;
      _dropFilenameSearch();
      _filenamePreview = preview;
      if (name.isNotEmpty) _source = source;
      _nameFilterPending = name.isNotEmpty;
      _verified = false;
      _loading = false;
      _searchPageLoading = false;
      _restoring = false;
      _error = null;
      _items = [];
      _hasMore = false;
    });
    if (name.isEmpty) {
      unawaited(_load(reset: true));
      return;
    }
    if (!_validFilenameQuery(name)) return;
    _nameFilterTimer = Timer(const Duration(milliseconds: 180), () {
      if (!mounted || _searchQuery != name) return;
      setState(() => _nameFilterPending = false);
      unawaited(_load(reset: true));
    });
  }

  String _pathParent(String path) {
    final slash = path.lastIndexOf('/');
    return slash < 0 ? '' : path.substring(0, slash);
  }

  String _entryParent(MobileWorkspaceDirectoryEntry entry) =>
      _projectSearchActive ? _pathParent(entry.relativePath) : _directory;

  String _selectionParent(List<MobileWorkspaceDirectoryEntry> entries) =>
      _projectSearchActive && entries.isNotEmpty
          ? _entryParent(entries.first) : _directory;

  String _childPath(String directory, String name) =>
      directory.isEmpty ? name : '$directory/$name';
  MobileExplorerDisplayMode _display = MobileExplorerDisplayMode.details;
  MobileWorkspaceThumbnailLoader? _thumbnails;
  bool get _usesDefaultCache => !_projectSearchActive && _view.isDefault && _display == MobileExplorerDisplayMode.details;
  bool _placesReady = false;
  bool _placesAvailable = false;
  bool _changingFavorite = false;
  final _scroll = ScrollController(keepScrollOffset: false);
  MobileRuntimeClient? _source;
  bool _verified = false;
  bool _creatingFolder = false;
  bool _copyBusy = false;
  bool _pasteDialogOpen = false;
  _ExplorerClipboard? _copied;
  bool _selecting = false;
  final Set<String> _selectedPaths = {};
  bool _restoring = false;
  bool _pageScheduled = false;
  MobileDirectoryScope get _scope =>
      (widget.hostId, widget.workspaceId, _directory, _showHidden);

  MobileRuntimeClient? _currentSource() {
    final state = ref.read(hostConnectionControllerProvider(widget.hostId));
    return state is AsyncData && !state.isLoading ? state.value : null;
  }

  String _directory = '';
  int _nextOffset = 0;
  int _generation = 0;
  bool _showHidden = false;
  bool _hasMore = false;
  bool _loading = false;
  bool _showingActions = false;
  String? _error;
  bool _requiresFullRefresh = false;
  bool _pendingPanelRefresh = false;
  bool _panelRefreshScheduled = false;
  late final _changeObserver = MobileWorkspaceChangeObserver(onChanged: _onHostFilesChanged);

  void _onHostFilesChanged() {
    if (!mounted) return;
    _cache.invalidateWorkspace(widget.hostId, widget.workspaceId);
    setState(() {
      _verified = false;
      _pendingPanelRefresh = true;
    });
  }

  @override
  void didUpdateWidget(covariant WorkspaceDirectoryBrowserScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.refreshRevision != widget.refreshRevision) {
      _invalidateFilenameCache();
      _pendingPanelRefresh = true;
    }
  }

  @override
  void initState() {
    super.initState();
    _cache = ref.read(mobileWorkspaceBrowseCacheProvider);
    _placesRepository = LocalWorkspaceDirectoryPlacesRepository(
      hostId: widget.hostId, workspaceId: widget.workspaceId,
    );
    _scroll.addListener(_onScroll);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) unawaited(_initializePlaces());
    });
  }

  @override
  void dispose() {
    _changeObserver.dispose();
    _generation++;
    _nameFilterTimer?.cancel();
    _dropFilenameSearch();
    _nameFilter.dispose();
    _thumbnails?.dispose();
    _scroll.removeListener(_onScroll);
    _scroll.dispose();
    super.dispose();
  }

  void _saveScroll() {
    if (_usesDefaultCache && _verified && !_restoring && !_nameFilterPending && _scroll.hasClients) {
      _cache.saveOffset(_scope, _source, _scroll.offset);
    }
  }

  void _onScroll() {
    _saveScroll();
    if (_pageScheduled ||
        _showingActions ||
        _nameFilterPending ||
        _searchPageLoading ||
        _copyBusy ||
        _pasteDialogOpen ||
        _loading ||
        _restoring ||
        !_verified ||
        !_hasMore ||
        _error != null ||
        !_nearPageEnd) {
      return;
    }
    _pageScheduled = true;
    final generation = _generation;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _pageScheduled = false;
      if (!mounted ||
          generation != _generation ||
          _showingActions ||
          _nameFilterPending ||
          _searchPageLoading ||
          _copyBusy ||
          _pasteDialogOpen ||
          _loading ||
          _restoring ||
          !_verified ||
          !_hasMore ||
          _error != null ||
          !_nearPageEnd ||
          !WorkspacePanelScope.routeIsCurrent(context) ||
          !identical(_currentSource(), _source)) {
        return;
      }
      unawaited(_load(reset: false));
    });
  }

  void _restoreScroll(int generation, double offset) {
    _restoring = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || generation != _generation) return;
      if (_scroll.hasClients) {
        _scroll.jumpTo(offset.clamp(0.0, _scroll.position.maxScrollExtent));
      }
      _restoring = false;
      _saveScroll();
    });
  }

  void _invalidateWorkspace() {
    _thumbnails?.dispose();
    _thumbnails = null;
    _cache.invalidateWorkspace(widget.hostId, widget.workspaceId);
    _filenamePreview = const [];
  }

  String get _parent {
    if (_directory.isEmpty) return '';
    final index = _directory.lastIndexOf('/');
    return index < 0 ? '' : _directory.substring(0, index);
  }

  Future<void> _initializePlaces() async {
    WorkspaceDirectoryPlaces? stored;
    try {
      stored = await _placesRepository.load().timeout(const Duration(seconds: 3));
    } on Object {
      _logger.warning('Local folder places are unavailable.');
    }
    if (!mounted) return;
    setState(() {
      _placesReady = true;
      _placesAvailable = stored != null;
      if (stored != null) {
        _places = stored;
        _directory = stored.lastDirectory;
      }
    });
    await _load(reset: true, fallbackToRoot: _directory.isNotEmpty);
  }

  Future<WorkspaceDirectoryPlaces?> _updatePlaces(
    WorkspaceDirectoryPlaces Function(WorkspaceDirectoryPlaces) change,
  ) async {
    if (!_placesAvailable) return null;
    try {
      final next = await _placesRepository.update(change);
      if (mounted) setState(() => _places = next);
      return next;
    } on Object {
      _logger.warning('Local folder places could not be saved.');
      return null;
    }
  }

  Future<void> _recordVerifiedDirectory(String directory) async {
    if (!_placesAvailable || !validWorkspaceDirectoryPlace(directory)) return;
    final saved = await _updatePlaces((places) => places.visit(directory));
    if (saved == null && mounted) {
      setState(() => _placesAvailable = false);
    }
  }

  Future<void> _toggleFolderFavorite() async {
    final client = _source;
    final directory = _directory;
    if (!_placesAvailable || _changingFavorite || !_verified || _loading ||
        _copyBusy || _pasteDialogOpen || _selecting || directory.isEmpty ||
        !validWorkspaceDirectoryPlace(directory) || client == null ||
        !identical(client, _currentSource())) {
      return;
    }
    if (!_places.favorites.contains(directory) &&
        _places.favorites.length >= WorkspaceDirectoryPlaces.favoriteLimit) {
      _copyNotice('Folder favorites are limited to ${WorkspaceDirectoryPlaces.favoriteLimit}. Remove one first.');
      return;
    }
    setState(() => _changingFavorite = true);
    try {
      final remove = _places.favorites.contains(directory);
      final next = await _updatePlaces((places) =>
          places.favorites.contains(directory) == remove
              ? places.toggleFavorite(directory) : places);
      if (!mounted) return;
      if (next == null) {
        _copyNotice('Could not save folder favorite.');
      } else if (!remove && !next.favorites.contains(directory)) {
        _copyNotice('Folder favorites are full.');
      }
    } finally {
      if (mounted) setState(() => _changingFavorite = false);
    }
  }

  Future<void> _openFolderPlaces() async {
    if (!_placesReady || _copyBusy || _pasteDialogOpen || _selecting ||
        _changingFavorite || _loading) {
      return;
    }
    if (!_placesAvailable) {
      _copyNotice('Saved folder places are unavailable on this device.');
      return;
    }
    final client = _currentSource();
    final generation = _generation;
    bool current() => mounted && _generation == generation &&
        identical(client, _currentSource());
    _pasteDialogOpen = true;
    String? selected;
    String? selectedNestedGit;
    try {
      final latest = await _placesRepository.load();
      if (!current() || !mounted) return;
      setState(() => _places = latest);
      selected = await showModalBottomSheet<String>(
        context: context,
        isScrollControlled: true,
        builder: (_) => WorkspaceDirectoryPlacesSheet(
          initialPlaces: latest,
          directory: _directory,
          onChange: (change) async => current() ? _updatePlaces(change) : null,
          onOpenNestedGit: client?.supportsNestedGitScope == true
              ? () => selectedNestedGit = _places.lastNestedGitRoot : null,
        ),
      );
    } on Object {
      if (current()) _copyNotice('Could not load saved folder places.');
    } finally {
      _pasteDialogOpen = false;
      if (mounted) setState(() {});
    }
    if (current() && selectedNestedGit != null && client != null) {
      await _openSavedNestedGitScope(selectedNestedGit!, client, generation);
      return;
    }
    if (!current() ||
        selected == null ||
        !validWorkspaceDirectoryPlace(selected)) {
      return;
    }
    _navigate(selected, fallbackToRoot: true);
  }

  Future<void> _openViewOptions() async {
    final client = _currentSource();
    if (!_placesReady ||
        client == null ||
        _loading ||
        _copyBusy ||
        _pasteDialogOpen ||
        _selecting ||
        !identical(client, _source)) {
      return;
    }
    final generation = _generation;
    final supportsView = client.supportsWorkspaceDirectoryView;
    _pasteDialogOpen = true;
    (MobileWorkspaceDirectoryView, MobileExplorerDisplayMode)? chosen;
    try {
      chosen = await showDialog<(MobileWorkspaceDirectoryView, MobileExplorerDisplayMode)>(
        context: context,
        builder: (_) => WorkspaceDirectoryViewSheet(
          view: _view, display: _display, supportsView: supportsView,
        ),
      );
    } finally {
      _pasteDialogOpen = false;
      if (mounted) setState(() {});
    }
    if (!mounted || chosen == null || generation != _generation ||
        !identical(client, _currentSource()) ||
        supportsView != client.supportsWorkspaceDirectoryView) {
      return;
    }
    final (view, display) = chosen;
    if (!view.valid || (!supportsView && !view.isDefault) ||
        (view.matchesEcho(_view.toJson()) && display == _display)) {
      return;
    }
    _saveScroll();
    setState(() {
      _view = view;
      _display = display;
    });
    await _load(reset: true);
  }

  void _clearFolderFilter() {
    if (_copyBusy ||
        _pasteDialogOpen ||
        _selecting ||
        _loading ||
        !_view.hasFilter) {
      return;
    }
    setState(
      () => _view = MobileWorkspaceDirectoryView(
        sort: _view.sort,
        descending: _view.descending,
        foldersFirst: _view.foldersFirst,
      ),
    );
    unawaited(_load(reset: true));
  }

  void _navigate(String directory, {bool fallbackToRoot = false}) {
    if (!_placesReady ||
        _copyBusy ||
        _pasteDialogOpen ||
        _selecting ||
        (directory == _directory && !_projectSearchActive)) {
      return;
    }
    _saveScroll();
    _clearProjectSearch();
    _directory = directory;
    unawaited(_load(reset: true, fallbackToRoot: fallbackToRoot));
  }

  Future<void> _openFile(
    String relativePath, {
    MobileWorkspaceContentHit? contentHit,
    WorkspaceFileShortcut? shortcut,
  }) async {
    var changed = false;
    await Navigator.of(context).push<void>(
      MaterialPageRoute<void>(
        builder: (_) => WorkspaceFileViewerScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          relativePath: relativePath,
          contentHit: contentHit,
          initialShortcut: shortcut,
          onPotentialChange: () {
            changed = true;
            _invalidateWorkspace();
          },
        ),
      ),
    );
    if (mounted && changed) await _load(reset: true);
  }

  Future<void> _quickOpen() async {
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!mounted) return;
      final path = await showWorkspaceFilePickerSheet(
        context,
        watchClient: client,
        workspaceId: widget.workspaceId,
        start: () => client.startWorkspaceQuickOpen(widget.workspaceId),
        search: (session, query) =>
            client.searchWorkspaceQuickOpen(session, query, limit: 100),
        stop: client.stopWorkspaceQuickOpen,
      );
      if (!mounted || path == null) return;
      await _openFile(path);
    } on Object catch (error, trace) {
      _logger.warning('Quick Open failed', error, trace);
      if (mounted) setState(() => _error = error.toString());
    }
  }

  Future<void> _contentSearch() async {
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!mounted || !client.supportsWorkspaceContentSearch) return;
      var changed = false;
      await Navigator.of(context).push<void>(
        MaterialPageRoute<void>(
          builder: (_) => WorkspaceContentSearchScreen(
            workspaceId: widget.workspaceId,
            historyRepository: LocalWorkspaceSearchHistoryRepository(
              hostId: widget.hostId,
              workspaceId: widget.workspaceId,
            ),
            cursorClient: client.supportsWorkspaceContentCursor ? client : null,
            changeSource: client,
            readForReplace: (path) => loadWorkspaceTextPreview(
              (offset, length) => client.readWorkspaceFile(
                workspaceId: widget.workspaceId,
                relativePath: path,
                offset: offset,
                length: length,
              ),
              maxBytes: maxMobileWorkspaceTextEditBytes,
            ),
            writeForReplace: client.supportsWorkspaceTextEdit
                ? (file) {
                    changed = true;
                    _invalidateWorkspace();
                    return client.saveWorkspaceText(
                      workspaceId: widget.workspaceId,
                      relativePath: file.relativePath,
                      expectedSha256: file.expectedSha256,
                      text: file.newText,
                    );
                  }
                : null,
            search: (query, caseSensitive) => client.searchWorkspaceContent(
              workspaceId: widget.workspaceId,
              query: query,
              caseSensitive: caseSensitive,
            ),
            openHit: (hit) => _openFile(hit.relativePath, contentHit: hit),
            resultViewer: (hit, index, navigation, loadingMore) =>
                WorkspaceFileViewerScreen(
                  key: ValueKey(index),
                  hostId: widget.hostId,
                  workspaceId: widget.workspaceId,
                  relativePath: hit.relativePath,
                  contentHit: hit,
                  searchNavigation: navigation,
                  searchNavigationBusy: loadingMore,
                  onPotentialChange: () {
                    changed = true;
                    _invalidateWorkspace();
                  },
                ),
            quickOpen: _quickOpen,
          ),
        ),
      );
      if (mounted && changed) await _load(reset: true);
    } on Object catch (error, trace) {
      _logger.warning('Content search unavailable', error, trace);
      if (mounted) setState(() => _error = 'Workspace search unavailable.');
    }
  }

  Future<void> _entryActions(MobileWorkspaceDirectoryEntry entry) async {
    if (_selecting || _pasteDialogOpen || _showingActions ||
        _copyBusy ||
        _loading ||
        !_verified ||
        !_items.contains(entry)) {
      return;
    }
    final client = ref
        .read(hostConnectionControllerProvider(widget.hostId))
        .value;
    final generation = _generation;
    if (client == null ||
        !identical(client, _source) ||
        !identical(client, _currentSource())) {
      return;
    }
    // Directories have no text mutation RPC; file operations are verified
    // against a fresh complete UTF-8 preview before opening a write dialog.
    final textCandidate =
        !entry.isDirectory &&
        entry.sizeBytes <= maxMobileWorkspaceTextEditBytes;
    _showingActions = true;
    _ExplorerAction? action;
    try {
      action = await showModalBottomSheet<_ExplorerAction>(
        context: context,
        useSafeArea: true,
        isScrollControlled: true,
        showDragHandle: true,
        builder: (sheetContext) {
          Widget item(_ExplorerAction action, IconData icon, String label) =>
              ListTile(
                leading: Icon(icon),
                title: Text(label),
                onTap: () => Navigator.of(sheetContext).pop(action),
              );
          return SafeArea(
            top: false,
            child: ConstrainedBox(
              constraints: BoxConstraints(
                maxHeight: MediaQuery.sizeOf(sheetContext).height * .78,
              ),
              child: ListView(
                shrinkWrap: true,
                children: [
                  ListTile(
                    title: Text(
                      entry.name,
                      maxLines: 2,
                      overflow: TextOverflow.ellipsis,
                      style: Theme.of(sheetContext).textTheme.titleMedium,
                    ),
                    subtitle: Text(
                      entry.relativePath,
                      maxLines: 3,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                  const Divider(height: 1),
                  item(
                    _ExplorerAction.open,
                    entry.isDirectory
                        ? Icons.folder_open
                        : Icons.description_outlined,
                    entry.isDirectory ? 'Open folder' : 'Open file',
                  ),
                  item(
                    _ExplorerAction.copyPath,
                    Icons.copy,
                    'Copy relative path',
                  ),
                  if (client.supportsWorkspaceEntryDetails && canInspectWorkspaceEntryDetails(entry))
                    item(_ExplorerAction.copyAbsolutePath, Icons.copy_outlined, 'Copy full Host path'),
                  if (client.supportsDesktopNavigation && canNavigateDesktopFile(entry))
                    item(_ExplorerAction.desktopNavigation, Icons.desktop_windows_outlined, 'Open / reveal on desktop'),
                  if (client.supportsNestedGitScope && canInspectNestedGitRoot(entry))
                    item(_ExplorerAction.nestedGitScope, Icons.account_tree_outlined, 'Use as Source Control Root'),
                  item(_ExplorerAction.details, Icons.info_outline,
                      entry.isDirectory ? 'Folder details' : 'File details'),
                  if (supportsWorkspaceFileHandoff && canExportWorkspaceEntry(entry) && _directImageEntry(entry))
                    item(_ExplorerAction.exportFile, Icons.file_download_outlined, 'Download / export file'),
                  if (entry.isDirectory && supportsWorkspaceFileHandoff &&
                      canZipWorkspaceSelection(_entryParent(entry), [entry], _showHidden))
                    item(_ExplorerAction.exportZip, Icons.folder_zip_outlined, 'Export folder as ZIP'),
                  if (client.supportsWorkspaceZipCreate &&
                      canCreateWorkspaceZipSelection(_entryParent(entry), [entry], _showHidden))
                    item(_ExplorerAction.createZip, Icons.folder_zip_outlined, 'Create ZIP on Host'),
                  item(_ExplorerAction.select, Icons.checklist, 'Select items'),
                  if (entry.isDirectory && client.supportsWorkspaceDirectoryRelocate) ...[
                    item(_ExplorerAction.renameFolder, Icons.drive_file_rename_outline, 'Rename folder'),
                    item(_ExplorerAction.cutFolder, Icons.content_cut, 'Cut folder'),
                  ],
                  if (entry.isDirectory && client.supportsWorkspaceDirectoryCopy) ...[
                    item(_ExplorerAction.copyFolder, Icons.copy_outlined, 'Copy folder'),
                    item(_ExplorerAction.duplicateFolder, Icons.copy_all_outlined, 'Duplicate folder'),
                  ],
                  if (entry.isDirectory && client.supportsWorkspaceTextCreate)
                    item(
                      _ExplorerAction.createHere,
                      Icons.note_add_outlined,
                      'New text file here',
                    ),
                  if (!entry.isDirectory && client.supportsWorkspaceFileDiff)
                    item(
                      _ExplorerAction.diff,
                      Icons.difference_outlined,
                      'View Git Changes',
                    ),
                  if (!entry.isDirectory &&
                      client.supportsWorkspaceGitFileHistory &&
                      isMobileGitFileHistoryPath(entry.relativePath))
                    item(
                      _ExplorerAction.history,
                      Icons.history,
                      'View File History',
                    ),
                  if (!entry.isDirectory &&
                      client.supportsWorkspaceGitFileLatest &&
                      isMobileGitFileHistoryPath(entry.relativePath))
                    item(
                      _ExplorerAction.compareLatest,
                      Icons.difference_outlined,
                      'Compare With Latest Git Revision',
                    ),
                  if (!entry.isDirectory &&
                      client.supportsWorkspaceGitFileCompare &&
                      isMobileGitFileHistoryPath(entry.relativePath))
                    item(
                      _ExplorerAction.compareBranch,
                      Icons.compare_arrows,
                      'Compare With Branch',
                    ),
                  if (!entry.isDirectory &&
                      client.supportsWorkspaceGitBlame &&
                      isMobileGitFileHistoryPath(entry.relativePath))
                    item(
                      _ExplorerAction.blame,
                      Icons.format_list_numbered,
                      'Git Blame',
                    ),
                  if (textCandidate && client.supportsWorkspaceTextEdit)
                    item(
                      _ExplorerAction.edit,
                      Icons.edit_outlined,
                      'Edit text',
                    ),
                  if (!entry.isDirectory &&
                      entry.sizeBytes <= maxMobileWorkspaceRegularRenameBytes &&
                      client.supportsWorkspaceRegularCopy)
                    item(_ExplorerAction.copyRegularFile, Icons.copy_outlined, 'Copy file')
                  else if (textCandidate && client.supportsWorkspaceTextCreate)
                    item(
                      _ExplorerAction.copyFile,
                      Icons.copy_outlined,
                      'Copy text file',
                    ),
                  if (!entry.isDirectory &&
                      entry.sizeBytes <= maxMobileWorkspaceRegularRenameBytes &&
                      client.supportsWorkspaceRegularMove)
                    item(
                      _ExplorerAction.cutRegularFile,
                      Icons.content_cut,
                      'Cut file',
                    )
                  else if (textCandidate && client.supportsWorkspaceTextMove)
                    item(
                      _ExplorerAction.cutFile,
                      Icons.content_cut,
                      'Cut text file',
                    ),
                  if (!entry.isDirectory &&
                      entry.sizeBytes <= maxMobileWorkspaceRegularRenameBytes &&
                      client.supportsWorkspaceRegularCopy)
                    item(_ExplorerAction.duplicateRegularFile, Icons.copy_all_outlined, 'Duplicate file')
                  else if (textCandidate && client.supportsWorkspaceTextCreate)
                    item(
                      _ExplorerAction.duplicate,
                      Icons.copy_all_outlined,
                      'Duplicate text file',
                    ),
                  if (!entry.isDirectory &&
                      entry.sizeBytes <= maxMobileWorkspaceRegularRenameBytes &&
                      client.supportsWorkspaceRegularRename)
                    item(
                      _ExplorerAction.regularRename,
                      Icons.drive_file_rename_outline,
                      'Rename file',
                    )
                  else if (textCandidate && client.supportsWorkspaceTextRename)
                    item(
                      _ExplorerAction.rename,
                      Icons.drive_file_rename_outline,
                      'Rename text file',
                    ),
                  if (textCandidate && client.supportsWorkspaceTextMove)
                    item(
                      _ExplorerAction.move,
                      Icons.drive_file_move_outline,
                      'Move text file',
                    ),
                  if (client.supportsWorkspaceNativeTrash &&
                      (entry.isDirectory || entry.sizeBytes <= maxMobileWorkspaceRegularRenameBytes))
                    item(
                      _ExplorerAction.nativeRecovery,
                      Icons.delete_outline,
                      entry.isDirectory ? 'Move folder to recovery' : 'Move file to recovery',
                    ),
                  if (textCandidate && client.supportsWorkspaceTextTrash)
                    item(
                      _ExplorerAction.recovery,
                      Icons.delete_outline,
                      'Move text file to recovery',
                    ),
                ],
              ),
            ),
          );
        },
      );
      if (!mounted ||
          action == null ||
          generation != _generation ||
          !_items.contains(entry) ||
          !_verified ||
          !identical(client, _currentSource())) {
        return;
      }
      switch (action) {
        case _ExplorerAction.open:
          if (entry.isDirectory) {
            _navigate(entry.relativePath);
          } else {
            await _openExplorerFile(entry);
          }
        case _ExplorerAction.details:
          await _showEntryDetails(entry, client, generation);
        case _ExplorerAction.exportFile:
          await _openExport(entry, client, generation);
        case _ExplorerAction.exportZip:
          await _openZip([entry], client, generation);
        case _ExplorerAction.createZip:
          await _openHostZip([entry], client, generation);
        case _ExplorerAction.copyPath:
          await Clipboard.setData(ClipboardData(text: entry.relativePath));
          if (mounted) {
            ScaffoldMessenger.of(context).showSnackBar(
              const SnackBar(content: MobileText('Relative path copied')),
            );
          }
        case _ExplorerAction.copyAbsolutePath:
          await _copyAbsolutePath(entry, client, generation);
        case _ExplorerAction.desktopNavigation:
          await _openDesktopNavigation(entry, client, generation);
        case _ExplorerAction.nestedGitScope:
          await _openNestedGitScope(entry, client, generation);
        case _ExplorerAction.copyFile:
          await _copyTextFile(entry, client, cut: false);
        case _ExplorerAction.copyRegularFile:
          await _selectRegularCopy(entry, client);
        case _ExplorerAction.duplicateRegularFile:
          await _selectRegularCopy(entry, client, duplicate: true);
        case _ExplorerAction.cutFile:
          await _copyTextFile(entry, client, cut: true);
        case _ExplorerAction.cutRegularFile:
          await _cutRegularFile(entry, client);
        case _ExplorerAction.cutFolder:
          await _selectFolderRelocation(entry, client);
        case _ExplorerAction.renameFolder:
          await _selectFolderRelocation(entry, client, rename: true);
        case _ExplorerAction.copyFolder:
          await _selectFolderRelocation(entry, client, copy: true);
        case _ExplorerAction.duplicateFolder:
          await _selectFolderRelocation(entry, client, copy: true, duplicate: true);
        case _ExplorerAction.createHere:
          await _createTextFile(directory: entry.relativePath);
        case _ExplorerAction.diff:
          await Navigator.of(context).push<void>(
            MaterialPageRoute(
              builder: (_) => WorkspaceFileDiffScreen(
                hostId: widget.hostId,
                workspaceId: widget.workspaceId,
                relativePath: entry.relativePath,
              ),
            ),
          );
        case _ExplorerAction.history:
          await Navigator.of(context).push<void>(
            MaterialPageRoute<void>(
              builder: (_) => WorkspaceGitFileHistoryScreen(
                hostId: widget.hostId,
                workspaceId: widget.workspaceId,
                relativePath: entry.relativePath,
              ),
            ),
          );
        case _ExplorerAction.edit:
          await _openFile(
            entry.relativePath,
            shortcut: WorkspaceFileShortcut.edit,
          );
        case _ExplorerAction.compareLatest:
          await Navigator.of(context).push<void>(
            MaterialPageRoute<void>(
              builder: (_) => WorkspaceGitFileLatestScreen(
                hostId: widget.hostId,
                workspaceId: widget.workspaceId,
                relativePath: entry.relativePath,
              ),
            ),
          );
        case _ExplorerAction.compareBranch:
          await Navigator.of(context).push<void>(
            MaterialPageRoute<void>(
              builder: (_) => WorkspaceGitFileCompareScreen(
                hostId: widget.hostId,
                workspaceId: widget.workspaceId,
                relativePath: entry.relativePath,
              ),
            ),
          );
        case _ExplorerAction.blame:
          await Navigator.of(context).push<void>(
            MaterialPageRoute<void>(
              builder: (_) => WorkspaceGitBlameScreen(
                hostId: widget.hostId,
                workspaceId: widget.workspaceId,
                relativePath: entry.relativePath,
              ),
            ),
          );
        case _ExplorerAction.duplicate:
          await _openFile(
            entry.relativePath,
            shortcut: WorkspaceFileShortcut.duplicate,
          );
        case _ExplorerAction.rename:
          await _openFile(
            entry.relativePath,
            shortcut: WorkspaceFileShortcut.rename,
          );
        case _ExplorerAction.regularRename:
          await _renameRegular(entry, client, generation);
        case _ExplorerAction.move:
          await _openFile(
            entry.relativePath,
            shortcut: WorkspaceFileShortcut.move,
          );
        case _ExplorerAction.recovery:
          await _openFile(
            entry.relativePath,
            shortcut: WorkspaceFileShortcut.recovery,
          );
        case _ExplorerAction.nativeRecovery:
          await _moveToNativeRecovery(entry, client, generation);
        case _ExplorerAction.select:
          _beginSelection(entry);
      }
    } on Object catch (error, trace) {
      _logger.warning('Explorer shortcut unavailable', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText(
              'File action unavailable. Refresh and try again.',
            ),
          ),
        );
      }
    } finally {
      _showingActions = false;
    }
  }

  List<MobileWorkspaceDirectoryEntry> get _selectedEntries => [
    for (final entry in _items)
      if (_selectedPaths.contains(entry.relativePath)) entry,
  ];

  void _beginSelection([MobileWorkspaceDirectoryEntry? entry]) {
    if (!_verified || _loading || _copyBusy || _pasteDialogOpen ||
        !identical(_source, _currentSource())) {
      return;
    }
    setState(() {
      _selecting = true;
      _selectedPaths.clear();
      if (entry != null && _items.contains(entry)) {
        _selectedPaths.add(entry.relativePath);
      }
    });
  }

  void _exitSelection() {
    if (_copyBusy || _pasteDialogOpen) return;
    setState(() {
      _selecting = false;
      _selectedPaths.clear();
    });
  }

  void _toggleSelection(MobileWorkspaceDirectoryEntry entry) {
    if (!_selecting || !_verified || _loading || _copyBusy || _pasteDialogOpen ||
        !_items.contains(entry) || !identical(_source, _currentSource())) {
      return;
    }
    if (!_selectedPaths.contains(entry.relativePath) && _selectedPaths.length >= _maxExplorerBatch) {
      _copyNotice(mobileText(context, 'Select at most {limit} items per batch.', {'limit': _maxExplorerBatch}));
      return;
    }
    setState(() {
      if (!_selectedPaths.remove(entry.relativePath)) {
        _selectedPaths.add(entry.relativePath);
      }
    });
  }

  void _selectLoadedItems() {
    if (!_selecting || !_verified || _loading || _copyBusy || _pasteDialogOpen ||
        !identical(_source, _currentSource())) {
      return;
    }
    final maximum = _items.length < _maxExplorerBatch ? _items.length : _maxExplorerBatch;
    setState(() {
      if (_selectedPaths.length == maximum) {
        _selectedPaths.clear();
      } else {
        for (final entry in _items) {
          if (_selectedPaths.length >= _maxExplorerBatch) break;
          _selectedPaths.add(entry.relativePath);
        }
      }
    });
    if (_items.length > _maxExplorerBatch && _selectedPaths.length == _maxExplorerBatch) {
      _copyNotice(mobileText(context, 'Batch limited to {limit} loaded items.', {'limit': _maxExplorerBatch}));
    }
  }

  bool _batchScopeCurrent(MobileRuntimeClient client, int generation, String directory) =>
      mounted && _generation == generation && _directory == directory &&
      _verified && !_loading && identical(_source, client) &&
      identical(_currentSource(), client) && WorkspacePanelScope.routeIsCurrent(context);

  bool _isDirectBatchSelection(List<MobileWorkspaceDirectoryEntry> entries) {
    final directory = _selectionParent(entries);
    final prefix = directory.isEmpty ? '' : '$directory/';
    return entries.every((entry) => isSafeMobileWorkspaceFileName(entry.name) &&
        entry.relativePath == '$prefix${entry.name}') &&
        entries.map((entry) => entry.relativePath.toLowerCase()).toSet().length == entries.length;
  }

  Future<void> _selectBatchClipboard({required bool cut}) async {
    final client = _source;
    final generation = _generation;
    final directory = _directory;
    final selected = _selectedEntries;
    final action = cut ? _BatchAction.move : _BatchAction.copy;
    if (client == null || _copyBusy || _pasteDialogOpen || !_selecting ||
        selected.isEmpty || selected.length != _selectedPaths.length ||
        selected.any((entry) => !_batchSupports(client, entry, action)) ||
        !_isDirectBatchSelection(selected)) {
      return;
    }
    bool current() => _batchScopeCurrent(client, generation, directory) &&
        _selecting && _selectedPaths.length == selected.length &&
        selected.every((entry) => _selectedPaths.contains(entry.relativePath) && _items.contains(entry));
    if (!current()) return;
    _pasteDialogOpen = true;
    setState(() => _copyBusy = true);
    String? reviewing;
    try {
      final items = <_ExplorerClipboard>[];
      for (final entry in selected) {
        if (!current()) return;
        reviewing = entry.relativePath;
        items.add(await _selectBatchSource(client, widget.workspaceId, entry, cut: cut));
        if (!current()) return;
      }
      setState(() {
        _copied = _BatchClipboard(client, items, cut: cut);
        _selecting = false;
        _selectedPaths.clear();
      });
      if (mounted) {
        _copyNotice(
        mobileText(context, '{count} items selected. Open a destination folder and tap Paste here.', {'count': items.length}),
      );
      }
    } on Object catch (error, trace) {
      _logger.warning('Batch source review failed', error, trace);
      if (current()) {
        if (mounted) { _copyNotice(mobileText(context, 'Cannot review {path}. No files were changed.', {'path': reviewing})); }
      }
    } finally {
      _pasteDialogOpen = false;
      if (mounted) setState(() => _copyBusy = false);
    }
  }

  Future<void> _pasteBatch(_BatchClipboard clipboard) async {
    final client = clipboard.source;
    final generation = _generation;
    final directory = _directory;
    bool current() => identical(_copied, clipboard) &&
        _batchScopeCurrent(client, generation, directory);
    if (_copyBusy || _pasteDialogOpen || _selecting || !current() ||
        !clipboard.canPasteInto(directory)) {
      return;
    }
    await _reviewAndRunBatch(
      client: client, directory: directory,
      action: clipboard.cut ? _BatchAction.move : _BatchAction.copy,
      current: current,
      prepare: () async {
        final destinations = _batchDestinations(clipboard, directory, {
          for (final entry in _items) entry.relativePath,
        });
        final prepared = <_BatchPrepared>[];
        for (var i = 0; i < clipboard.entries.length; i++) {
          if (!current()) throw StateError('Batch scope changed.');
          final (name, path) = destinations[i];
          prepared.add(await _prepareBatchDestination(
            widget.workspaceId, clipboard.entries[i], directory, name, path,
          ));
          if (!current()) throw StateError('Batch scope changed.');
        }
        return prepared;
      },
    );
  }

  Future<void> _renameSelectedBatch() async {
    final client = _source;
    final generation = _generation;
    final anchor = _directory;
    final selected = _selectedEntries;
    final directory = _selectionParent(selected);
    if (client == null || _copyBusy || _pasteDialogOpen || !_selecting ||
        selected.isEmpty || selected.length != _selectedPaths.length ||
        selected.any((entry) => !_batchSupports(client, entry, _BatchAction.rename)) ||
        !_isDirectBatchSelection(selected)) {
      return;
    }
    bool current() => _batchScopeCurrent(client, generation, anchor) &&
        _selecting && _selectedPaths.length == selected.length &&
        selected.every((entry) => _selectedPaths.contains(entry.relativePath) &&
            _items.contains(entry) && _batchSupports(client, entry, _BatchAction.rename));
    if (!current()) return;
    _pasteDialogOpen = true;
    List<_RenamePlanItem>? plan;
    try {
      plan = await showDialog<List<_RenamePlanItem>>(
        context: context,
        builder: (_) => _BatchRenameDialog(
          entries: List.unmodifiable(selected),
          directory: directory,
          existing: {for (final entry in _items) entry.relativePath},
        ),
      );
    } finally {
      _pasteDialogOpen = false;
    }
    if (!mounted || !current() || plan == null || plan.isEmpty) return;
    final reviewedPlan = plan;
    await _reviewAndRunBatch(
      client: client, directory: directory,
      action: _BatchAction.rename, current: current,
      prepare: () async {
        final prepared = <_BatchPrepared>[];
        for (final item in reviewedPlan) {
          if (!current()) throw StateError('Batch scope changed.');
          prepared.add(await _prepareBatchRename(client, widget.workspaceId, directory, item, current));
          if (!current()) throw StateError('Batch scope changed.');
        }
        return prepared;
      },
    );
  }

  Future<void> _recoverSelectedBatch() async {
    final client = _source;
    final generation = _generation;
    final anchor = _directory;
    final selected = _selectedEntries;
    final directory = _selectionParent(selected);
    if (client == null || _copyBusy || _pasteDialogOpen || !_selecting ||
        selected.isEmpty || selected.length != _selectedPaths.length ||
        selected.any((entry) => !_batchSupports(client, entry, _BatchAction.recovery)) ||
        !_isDirectBatchSelection(selected)) {
      return;
    }
    final crossVolume = client.supportsWorkspaceCrossVolumeTrash;
    bool current() => _batchScopeCurrent(client, generation, anchor) &&
        _selecting && _selectedPaths.length == selected.length &&
        selected.every((entry) => _selectedPaths.contains(entry.relativePath) && _items.contains(entry)) &&
        (!crossVolume || client.supportsWorkspaceCrossVolumeTrash);
    if (!current()) return;
    await _reviewAndRunBatch(
      client: client, directory: directory,
      action: _BatchAction.recovery, current: current, crossVolume: crossVolume,
      prepare: () async {
        final prepared = <_BatchPrepared>[];
        for (final entry in selected) {
          if (!current()) throw StateError('Batch scope changed.');
          prepared.add(await _prepareBatchRecovery(client, widget.workspaceId, entry, crossVolume));
          if (!current()) throw StateError('Batch scope changed.');
        }
        return prepared;
      },
    );
  }

  Future<void> _reviewAndRunBatch({
    required MobileRuntimeClient client,
    required String directory,
    required _BatchAction action,
    required bool Function() current,
    required Future<List<_BatchPrepared>> Function() prepare,
    bool crossVolume = false,
  }) async {
    if (_copyBusy || _pasteDialogOpen || !current()) return;
    _pasteDialogOpen = true;
    setState(() => _copyBusy = true);
    List<_BatchPrepared> prepared = [];
    var approved = false;
    var confirmed = 0;
    int? uncertain;
    final verb = _batchLabel(action);
    try {
      prepared = await prepare();
      if (!mounted || !current() || prepared.isEmpty) return;
      setState(() => _copyBusy = false);
      final accepted = await showDialog<bool>(
        context: context,
        builder: (dialog) => AlertDialog(
          title: MobileText('{action} {count} items?', values: {'action': mobileText(dialog, verb), 'count': prepared.length}),
          scrollable: true,
          content: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                action == _BatchAction.recovery
                    ? mobileText(dialog, 'Items will be recoverable on the Host. No existing path will be overwritten.')
                    : mobileText(dialog, 'Destination folder: /{path}. No existing path will be overwritten.', {'path': directory}),
              ),
              if (action == _BatchAction.move)
                const MobileText('Move requires the same filesystem.'),
              if (action == _BatchAction.rename)
                const MobileText(
                  'Only the listed changed names will be renamed. Unchanged items are skipped.',
                ),
              if (action == _BatchAction.recovery && crossVolume)
                const MobileText(
                  'Cross-volume recovery verifies a complete copy first. ACLs, timestamps and filesystem metadata may differ.',
                ),
              if (action == _BatchAction.copy)
                const MobileText(
                  'Copies preserve file bytes, not all original filesystem metadata.',
                ),
              const SizedBox(height: 8),
              const MobileText(
                'Items are processed one at a time. If a request fails, remaining items are not attempted. Completed items are not rolled back.',
              ),
              const SizedBox(height: 8),
              for (final item in prepared) ...[
                const Divider(),
                Text('/${item.source}'),
                if (action != _BatchAction.recovery)
                  MobileText('To: /{path}', values: {'path': item.destination}),
                MobileText(item.details, values: item.detailValues, style: Theme.of(dialog).textTheme.bodySmall),
              ],
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(dialog).pop(false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.of(dialog).pop(true),
              child: MobileText(verb),
            ),
          ],
        ),
      );
      if (accepted != true || !mounted || !current()) return;
      approved = true;
      setState(() => _copyBusy = true);
      _invalidateWorkspace();
      for (var i = 0; i < prepared.length; i++) {
        if (!current()) break;
        try {
          await prepared[i].execute();
          confirmed++;
        } on Object catch (error, trace) {
          uncertain = i;
          _logger.warning(
            'Batch item not confirmed: ${prepared[i].source}',
            error,
            trace,
          );
          break;
        }
      }
    } on Object catch (error, trace) {
      _logger.warning('Batch review unavailable', error, trace);
      if (current()) {
        if (mounted) {
          _copyNotice(
          mobileText(context, 'Batch review failed. No items were changed. Check the source and destination.'),
        );
        }
      }
    } finally {
      _pasteDialogOpen = false;
      if (mounted) {
        if (approved) {
          setState(() {
            _copied = null;
            _selecting = false;
            _selectedPaths.clear();
          });
          _invalidateWorkspace();
          if ((_projectSearchActive || _directory == directory) &&
              identical(client, _currentSource())) {
            await _load(reset: true);
          }
        }
        if (mounted) setState(() => _copyBusy = false);
      }
    }
    if (!approved || !mounted || !WorkspacePanelScope.routeIsCurrent(context)) {
      return;
    }
    final notAttempted =
        prepared.length - confirmed - (uncertain == null ? 0 : 1);
    await showDialog<void>(
      context: context,
      builder: (dialog) => AlertDialog(
        title: MobileText('{action} results', values: {'action': mobileText(dialog, verb)}),
        scrollable: true,
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            MobileText('{confirmed} of {total} confirmed', values: {'confirmed': confirmed, 'total': prepared.length}),
            if (uncertain != null)
              const MobileText('1 not confirmed. Refresh before trying again.'),
            if (notAttempted > 0) MobileText('{count} not attempted', values: {'count': notAttempted}),
            for (var i = 0; i < prepared.length; i++)
              ListTile(
                dense: true,
                contentPadding: EdgeInsets.zero,
                leading: Icon(
                  i < confirmed
                      ? Icons.check_circle_outline
                      : i == uncertain
                      ? Icons.warning_amber_outlined
                      : Icons.remove_circle_outline,
                ),
                title: Text('/${prepared[i].source}'),
                subtitle: MobileText(
                  i < confirmed
                      ? 'Completed'
                      : i == uncertain
                      ? 'Not confirmed'
                      : 'Not attempted',
                ),
              ),
          ],
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(dialog).pop(),
            child: const MobileText('Done'),
          ),
        ],
      ),
    );
  }

  Widget _selectionBar(MobileRuntimeClient? client, bool verified) {
    final entries = _selectedEntries;
    final enabled = client != null && verified && !_loading && !_copyBusy && !_pasteDialogOpen &&
        entries.isNotEmpty && entries.length == _selectedPaths.length && _isDirectBatchSelection(entries);
    bool supports(_BatchAction action) => enabled && entries.every((entry) => _batchSupports(client, entry, action));
    final canZip = enabled && supportsWorkspaceFileHandoff &&
        canZipWorkspaceSelection(_selectionParent(entries), entries, _showHidden);
    final canCreateZip = enabled && client.supportsWorkspaceZipCreate &&
        canCreateWorkspaceZipSelection(_selectionParent(entries), entries, _showHidden);
    return SafeArea(
      top: false,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            MobileText(
              '{count} selected · max {limit}',
              values: {
                'count': _selectedPaths.length,
                'limit': _maxExplorerBatch,
              },
              key: const ValueKey('directory-selection-count'),
            ),
            Wrap(
              alignment: WrapAlignment.spaceBetween,
              spacing: 4,
              runSpacing: 4,
              children: [
                TextButton.icon(
                  key: const ValueKey('directory-batch-copy'),
                  onPressed: supports(_BatchAction.copy)
                      ? () => _selectBatchClipboard(cut: false)
                      : null,
                  icon: const Icon(Icons.copy_outlined, size: 18),
                  label: const MobileText('Copy'),
                ),
                TextButton.icon(
                  key: const ValueKey('directory-batch-move'),
                  onPressed: supports(_BatchAction.move)
                      ? () => _selectBatchClipboard(cut: true)
                      : null,
                  icon: const Icon(Icons.content_cut, size: 18),
                  label: const MobileText('Cut'),
                ),
                TextButton.icon(
                  key: const ValueKey('directory-batch-rename'),
                  onPressed: supports(_BatchAction.rename)
                      ? _renameSelectedBatch
                      : null,
                  icon: const Icon(Icons.drive_file_rename_outline, size: 18),
                  label: const MobileText('Rename'),
                ),
                TextButton.icon(
                  key: const ValueKey('directory-batch-recovery'),
                  onPressed: supports(_BatchAction.recovery)
                      ? _recoverSelectedBatch
                      : null,
                  icon: const Icon(Icons.delete_outline, size: 18),
                  label: const MobileText('Recovery'),
                ),
                if (supportsWorkspaceFileHandoff ||
                    (client?.supportsWorkspaceZipCreate ?? false))
                  TextButton.icon(
                    key: const ValueKey('directory-batch-zip'),
                    onPressed: canZip || canCreateZip
                        ? () => _chooseZipAction(
                            entries,
                            client,
                            _generation,
                            canZip,
                            canCreateZip,
                          )
                        : null,
                    icon: const Icon(Icons.folder_zip_outlined, size: 18),
                    label: const MobileText('ZIP'),
                  ),
              ],
            ),
            if (entries.isNotEmpty &&
                !supports(_BatchAction.copy) &&
                !supports(_BatchAction.move) &&
                !supports(_BatchAction.rename) &&
                !supports(_BatchAction.recovery) &&
                !canZip &&
                !canCreateZip &&
                !_copyBusy &&
                !_loading)
              MobileText(
                _projectSearchActive && !_isDirectBatchSelection(entries)
                    ? 'Batch actions require items in the same folder.'
                    : 'No common batch action for the selected items.',
              ),
          ],
        ),
      ),
    );
  }

  Future<void> _moveToNativeRecovery(
    MobileWorkspaceDirectoryEntry entry,
    MobileRuntimeClient client,
    int generation,
  ) async {
    if (_copyBusy || _pasteDialogOpen || !client.supportsWorkspaceNativeTrash ||
        (!entry.isDirectory && entry.sizeBytes > maxMobileWorkspaceRegularRenameBytes)) {
      return;
    }
    final directory = _directory;
    bool current() => mounted && _generation == generation &&
        _directory == directory && _verified && !_loading &&
        _items.contains(entry) && identical(_source, client) &&
        identical(_currentSource(), client) && client.supportsWorkspaceNativeTrash &&
        WorkspacePanelScope.routeIsCurrent(context);
    if (!current()) return;
    var attempted = false;
    _pasteDialogOpen = true;
    try {
      setState(() => _copyBusy = true);
      final review = await client.reviewWorkspaceNativeTrash(
        workspaceId: widget.workspaceId, relativePath: entry.relativePath,
        isDirectory: entry.isDirectory,
      );
      if (!mounted || !current()) return;
      if (review.workspaceId != widget.workspaceId ||
          review.relativePath != entry.relativePath || review.isDirectory != entry.isDirectory ||
          (!entry.isDirectory && review.sizeBytes != entry.sizeBytes)) {
        throw StateError('Host reviewed a different recovery item.');
      }
      setState(() => _copyBusy = false);
      final crossVolume = client.supportsWorkspaceCrossVolumeTrash;
      final accepted = await showDialog<bool>(
        context: context,
        builder: (dialog) => AlertDialog(
          title: MobileText(
            entry.isDirectory
                ? 'Move folder to recovery?'
                : 'Move file to recovery?',
          ),
          scrollable: true,
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              SelectableText('/${entry.relativePath}'),
              const SizedBox(height: 12),
              Text('${review.entryCount} entries · ${review.sizeBytes} bytes'),
              const SizedBox(height: 12),
              Text(
                crossVolume
                    ? 'The original is moved to the Host recovery store without overwriting. On another volume, the Host verifies a complete copy before retiring the original. File bytes and folders are preserved, but original ACLs, timestamps and filesystem metadata may differ. Unsupported data streams are refused.'
                    : 'The original is moved to the Host recovery store. It can be restored without overwriting another file. The recovery store must be on the same filesystem.',
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(dialog).pop(false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.of(dialog).pop(true),
              child: const MobileText('Move to recovery'),
            ),
          ],
        ),
      );
      if (accepted != true || !current()) return;
      attempted = true;
      setState(() {
        _copyBusy = true;
        final path = _copied?.relativePath.toLowerCase();
        final original = entry.relativePath.toLowerCase();
        if (path == original || (path?.startsWith('$original/') ?? false)) {
          _copied = null;
        }
      });
      _invalidateWorkspace();
      final receipt = await client.moveWorkspaceNativeToTrash(review, allowCrossVolume: crossVolume);
      if (!receipt.isNative || receipt.relativePath != review.relativePath ||
          receipt.isDirectory != review.isDirectory || receipt.sha256 != review.sha256 ||
          receipt.entryCount != review.entryCount || receipt.sizeBytes != review.sizeBytes) {
        throw StateError('Recovery receipt did not match.');
      }
      if (current()) _copyNotice('Moved to recovery: ${entry.relativePath}');
    } on Object catch (error, trace) {
      _logger.warning('Native recovery operation not confirmed', error, trace);
      _copyNotice(attempted
          ? 'Recovery operation not confirmed. Check the recovery list and refresh before retrying.'
          : 'Cannot review this item. Refresh and try again.');
    } finally {
      _pasteDialogOpen = false;
      if (mounted) {
        if (attempted && _directory == directory && identical(client, _currentSource())) {
          await _load(reset: true);
        }
        if (mounted) setState(() => _copyBusy = false);
      }
    }
  }

  Future<void> _renameRegular(
    MobileWorkspaceDirectoryEntry entry,
    MobileRuntimeClient client,
    int generation,
  ) async {
    bool current() =>
        mounted &&
        generation == _generation &&
        _verified &&
        !_loading &&
        _items.contains(entry) &&
        identical(client, _source) &&
        identical(client, _currentSource()) &&
        client.supportsWorkspaceRegularRename &&
        WorkspacePanelScope.routeIsCurrent(context);
    if (!current() || entry.isDirectory) return;
    var entered = entry.name;
    final newName = await showDialog<String>(
      context: context,
      builder: (dialog) => StatefulBuilder(
        builder: (context, update) => AlertDialog(
          title: const MobileText('Rename file'),
          scrollable: true,
          content: TextFormField(
            initialValue: entry.name,
            autofocus: true,
            decoration: InputDecoration(
              labelText: mobileText(context, 'New filename'),
            ),
            onChanged: (text) => update(() => entered = text),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(dialog).pop(),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed:
                  isSafeMobileWorkspaceFileName(entered) &&
                      entered.toLowerCase() != entry.name.toLowerCase()
                  ? () => Navigator.of(dialog).pop(entered)
                  : null,
              child: const MobileText('Review'),
            ),
          ],
        ),
      ),
    );
    if (newName == null || !current()) return;
    var attempted = false;
    try {
      setState(() => _copyBusy = true);
      final review = await client.reviewWorkspaceRegularRename(
        workspaceId: widget.workspaceId,
        relativePath: entry.relativePath,
        newName: newName,
      );
      if (!mounted || !current()) return;
      final expected = _childPath(_entryParent(entry), newName);
      if (review.workspaceId != widget.workspaceId ||
          review.relativePath != entry.relativePath ||
          review.destination != expected ||
          review.sizeBytes != entry.sizeBytes) {
        throw StateError(
          'File changed since listing; refresh and review again.',
        );
      }
      setState(() => _copyBusy = false);
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (dialog) => AlertDialog(
          title: const MobileText('Confirm rename'),
          scrollable: true,
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const MobileText('From'),
              SelectableText(review.relativePath),
              const SizedBox(height: 12),
              const MobileText('To'),
              SelectableText(review.destination),
              const SizedBox(height: 12),
              Text('${review.sizeBytes} bytes · no download or overwrite'),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(dialog).pop(false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.of(dialog).pop(true),
              child: const MobileText('Rename'),
            ),
          ],
        ),
      );
      if (confirmed != true || !current()) return;
      attempted = true;
      setState(() => _copyBusy = true);
      _invalidateWorkspace();
      final result = await client.renameWorkspaceRegularFile(review);
      if (result != expected) {
        throw StateError('Unconfirmed rename result');
      }
      _copyNotice('Renamed to $newName');
    } on Object catch (error, trace) {
      _logger.warning('Regular file rename not confirmed', error, trace);
      _copyNotice(attempted
          ? 'Rename not confirmed. Refresh the folder before retrying.'
          : 'Cannot review rename. Refresh the folder or choose another name.');
    } finally {
      if (mounted) {
        if (attempted && generation == _generation) {
          await _load(reset: true);
        }
        if (mounted) setState(() => _copyBusy = false);
      }
    }
  }

  void _copyNotice(String message) {
    if (!mounted) return;
    ScaffoldMessenger.of(context)
      ..clearSnackBars()
      ..showSnackBar(SnackBar(content: Text(message)));
  }

  bool _copyScopeCurrent(
    MobileRuntimeClient client,
    int generation,
    String directory, {
    required bool cut,
  }) =>
      mounted &&
      _generation == generation &&
      _directory == directory &&
      _verified &&
      !_loading &&
      identical(client, _source) &&
      identical(client, _currentSource()) &&
      (cut
          ? client.supportsWorkspaceTextMove
          : client.supportsWorkspaceTextCreate) &&
      WorkspacePanelScope.routeIsCurrent(context);

  Future<MobileWorkspaceTextPreview> _readCopySource(
    MobileRuntimeClient client,
    String path,
    bool Function() current,
  ) => loadWorkspaceTextPreview((offset, length) {
    if (!current()) throw StateError('Connection or folder changed.');
    return client.readWorkspaceFile(
      workspaceId: widget.workspaceId,
      relativePath: path,
      offset: offset,
      length: length,
    );
  }, maxBytes: maxMobileWorkspaceTextEditBytes);

  Future<void> _copyTextFile(
    MobileWorkspaceDirectoryEntry entry,
    MobileRuntimeClient client, {
    required bool cut,
  }) async {
    if (_copyBusy ||
        _pasteDialogOpen ||
        entry.isDirectory ||
        !(cut
            ? client.supportsWorkspaceTextMove
            : client.supportsWorkspaceTextCreate) ||
        entry.sizeBytes > maxMobileWorkspaceTextEditBytes) {
      return;
    }
    final directory = _directory;
    final generation = _generation;
    final expectedPath = _childPath(_entryParent(entry), entry.name);
    bool current() =>
        _copyScopeCurrent(client, generation, directory, cut: cut) &&
        _items.contains(entry) &&
        entry.relativePath == expectedPath;
    if (!current()) return;
    setState(() {
      _copyBusy = true;
      _copied = null;
    });
    try {
      final preview = await _readCopySource(
        client,
        entry.relativePath,
        current,
      );
      if (!current()) return;
      if (preview.relativePath != entry.relativePath ||
          exactWorkspaceDuplicateText(preview) == null) {
        _copyNotice(
          '${cut ? 'Cut' : 'Copy'} requires a complete verified UTF-8 text file up to 256 KiB.',
        );
        return;
      }
      setState(() => _copied = _CopiedWorkspaceText(client, preview, cut: cut));
      _copyNotice(
        cut
            ? 'File selected for move. Open another folder and tap Paste here.'
            : 'File copied. Open a destination folder and tap Paste here.',
      );
    } on Object catch (error, trace) {
      _logger.warning('Explorer copy source unavailable', error, trace);
      _copyNotice(
        cut
            ? 'Cannot cut this file. Refresh and try again.'
            : 'Cannot copy this file. Refresh and try again.',
      );
    } finally {
      if (mounted) setState(() => _copyBusy = false);
    }
  }

  bool _regularMoveScopeCurrent(MobileRuntimeClient client, int generation, String directory) =>
      mounted && _generation == generation && _directory == directory &&
      _verified && !_loading && identical(client, _source) &&
      identical(client, _currentSource()) && client.supportsWorkspaceRegularMove &&
      WorkspacePanelScope.routeIsCurrent(context);

  Future<void> _cutRegularFile(MobileWorkspaceDirectoryEntry entry, MobileRuntimeClient client) async {
    if (_copyBusy || _pasteDialogOpen || entry.isDirectory ||
        entry.sizeBytes > maxMobileWorkspaceRegularRenameBytes) {
      return;
    }
    final directory = _directory;
    final generation = _generation;
    bool current() =>
        _regularMoveScopeCurrent(client, generation, directory) &&
        _items.contains(entry);
    if (!current()) return;
    setState(() {
      _copyBusy = true;
      _copied = null;
    });
    try {
      final selection = await client.selectWorkspaceRegularMove(
        workspaceId: widget.workspaceId, relativePath: entry.relativePath,
      );
      if (!current()) return;
      if (selection.workspaceId != widget.workspaceId ||
          selection.relativePath != entry.relativePath ||
          selection.sizeBytes != entry.sizeBytes) {
        throw StateError('Source changed since listing.');
      }
      setState(() => _copied = _RegularCut(client, selection));
      _copyNotice('File selected for move. Open another folder and tap Paste here.');
    } on Object catch (error, trace) {
      _logger.warning('Regular file cut unavailable', error, trace);
      _copyNotice('Cannot cut this file. Refresh and try again.');
    } finally {
      if (mounted) setState(() => _copyBusy = false);
    }
  }

  Future<void> _pasteRegularFile(_RegularCut copied) async {
    final client = copied.source;
    final directory = _directory;
    final generation = _generation;
    bool current() =>
        identical(_copied, copied) &&
        _regularMoveScopeCurrent(client, generation, directory);
    if (_copyBusy ||
        _pasteDialogOpen ||
        !current() ||
        !copied.canPasteInto(directory)) {
      return;
    }
    final destination = workspaceCopyPath(
      copied.relativePath,
      directory,
      copied.relativePath.split('/').last,
    );
    var attempted = false;
    _pasteDialogOpen = true;
    try {
      setState(() => _copyBusy = true);
      final review = await client.reviewWorkspaceRegularMove(
        source: copied.selection,
        destinationDirectory: directory,
      );
      if (!mounted || !current()) return;
      if (review.workspaceId != widget.workspaceId ||
          review.relativePath != copied.relativePath ||
          review.destination != destination ||
          review.sizeBytes != copied.selection.sizeBytes) {
        throw StateError('Host reviewed another file or destination.');
      }
      setState(() => _copyBusy = false);
      final approved = await showDialog<bool>(
        context: context,
        builder: (dialog) => AlertDialog(
          title: const MobileText('Move cut file?'),
          scrollable: true,
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const MobileText('From'),
              SelectableText('/${copied.relativePath}'),
              const SizedBox(height: 12),
              const MobileText('To'),
              SelectableText('/$destination'),
              const SizedBox(height: 12),
              Text(
                '${review.sizeBytes} bytes · same filesystem, no download or overwrite',
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(dialog).pop(false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.of(dialog).pop(true),
              child: const MobileText('Move'),
            ),
          ],
        ),
      );
      if (!mounted || approved != true || !current()) return;
      attempted = true;
      setState(() => _copyBusy = true);
      _invalidateWorkspace();
      final receipt = await client.moveWorkspaceRegularFile(review);
      if (receipt != destination) {
        throw StateError('Move receipt did not match.');
      }
      if (!current()) return;
      setState(() => _copied = null);
      _copyNotice('Moved $destination');
    } on Object catch (error, trace) {
      _logger.warning('Regular file move not confirmed', error, trace);
      if (mounted && identical(_copied, copied)) setState(() => _copied = null);
      _copyNotice(
        attempted
            ? 'Move not confirmed. Refresh before cutting again.'
            : 'Source changed or destination unavailable. Cut the file again.',
      );
    } finally {
      _pasteDialogOpen = false;
      if (mounted) {
        if (attempted &&
            _directory == directory &&
            identical(client, _currentSource())) {
          await _load(reset: true);
        }
        if (mounted) setState(() => _copyBusy = false);
      }
    }
  }

  bool _regularCopyScopeCurrent(MobileRuntimeClient client, int generation, String directory) =>
      mounted && _generation == generation && _directory == directory &&
      _verified && !_loading && identical(client, _source) &&
      identical(client, _currentSource()) && client.supportsWorkspaceRegularCopy &&
      WorkspacePanelScope.routeIsCurrent(context);

  Future<void> _selectRegularCopy(
    MobileWorkspaceDirectoryEntry entry, MobileRuntimeClient client, {bool duplicate = false}
  ) async {
    if (_copyBusy || _pasteDialogOpen || entry.isDirectory ||
        entry.sizeBytes > maxMobileWorkspaceRegularRenameBytes) {
      return;
    }
    final directory = _directory;
    final generation = _generation;
    bool current() =>
        _regularCopyScopeCurrent(client, generation, directory) && _items.contains(entry);
    if (!current()) return;
    setState(() {
      _copyBusy = true;
      if (!duplicate) _copied = null;
    });
    _RegularCopy? selected;
    try {
      final selection = await client.selectWorkspaceRegularCopy(
        workspaceId: widget.workspaceId, relativePath: entry.relativePath,
      );
      if (!current()) return;
      if (selection.workspaceId != widget.workspaceId ||
          selection.relativePath != entry.relativePath ||
          selection.sizeBytes != entry.sizeBytes) {
        throw StateError('Source changed since listing.');
      }
      selected = _RegularCopy(client, selection);
      if (!duplicate) {
        setState(() => _copied = selected);
        _copyNotice('File copied. Open a destination folder and tap Paste here.');
      }
    } on Object catch (error, trace) {
      _logger.warning('Regular file copy unavailable', error, trace);
      _copyNotice('Cannot select this file. Refresh and try again.');
    } finally {
      if (mounted) setState(() => _copyBusy = false);
    }
    if (duplicate && selected != null && current()) {
      await _pasteRegularCopy(selected, duplicate: true);
    }
  }

  Future<void> _pasteRegularCopy(_RegularCopy copied, {bool duplicate = false}) async {
    final client = copied.source;
    final anchor = _directory;
    final directory = duplicate && _projectSearchActive ? _pathParent(copied.relativePath) : anchor;
    final generation = _generation;
    bool current() => (duplicate || identical(_copied, copied)) &&
        _regularCopyScopeCurrent(client, generation, anchor);
    if (_copyBusy || _pasteDialogOpen || !current()) return;
    final sourceName = copied.relativePath.split('/').last;
    String? target(String name) {
      try {
        return workspaceCopyPath(copied.relativePath, directory, name);
      } on ArgumentError {
        return null;
      }
    }
    var name = target(sourceName) == null
        ? suggestWorkspaceDuplicateName(sourceName) : sourceName;
    var attempted = false;
    _pasteDialogOpen = true;
    try {
      final chosen = await showDialog<String>(
        context: context,
        builder: (dialog) => StatefulBuilder(
          builder: (context, update) => AlertDialog(
            title: MobileText(duplicate ? 'Duplicate file' : 'Paste file'),
            scrollable: true,
            content: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                MobileText(
                  'From: {path}',
                  values: {'path': '/${copied.relativePath}'},
                ),
                MobileText(
                  'To folder: {path}',
                  values: {'path': '/$directory'},
                ),
                const SizedBox(height: 12),
                TextFormField(
                  initialValue: name,
                  decoration: InputDecoration(
                    labelText: mobileText(context, 'Copy filename'),
                  ),
                  onChanged: (value) => update(() => name = value),
                ),
              ],
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.of(dialog).pop(),
                child: const MobileText('Cancel'),
              ),
              FilledButton(
                onPressed: target(name) == null
                    ? null
                    : () => Navigator.of(dialog).pop(name),
                child: const MobileText('Review'),
              ),
            ],
          ),
        ),
      );
      if (!mounted || chosen == null || !current()) return;
      final destination = target(chosen);
      if (destination == null) return;
      setState(() => _copyBusy = true);
      final review = await client.reviewWorkspaceRegularCopy(
        source: copied.selection, destinationDirectory: directory, newName: chosen,
      );
      if (!mounted || !current()) return;
      if (review.workspaceId != widget.workspaceId ||
          review.relativePath != copied.relativePath ||
          review.destination != destination ||
          review.sizeBytes != copied.selection.sizeBytes) {
        throw StateError('Host reviewed another file or destination.');
      }
      setState(() => _copyBusy = false);
      final approved = await showDialog<bool>(
        context: context,
        builder: (dialog) => AlertDialog(
          title: const MobileText('Confirm file copy'),
          scrollable: true,
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const MobileText('From'),
              SelectableText('/${copied.relativePath}'),
              const SizedBox(height: 12),
              const MobileText('To'),
              SelectableText('/$destination'),
              const SizedBox(height: 12),
              Text(
                '${review.sizeBytes} bytes · independent copy, no download or overwrite',
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(dialog).pop(false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.of(dialog).pop(true),
              child: const MobileText('Copy'),
            ),
          ],
        ),
      );
      if (!mounted || approved != true || !current()) return;
      attempted = true;
      setState(() => _copyBusy = true);
      _invalidateWorkspace();
      final receipt = await client.copyWorkspaceRegularFile(review);
      if (receipt != destination) {
        throw StateError('Copy receipt did not match.');
      }
      if (!current()) return;
      if (!duplicate) setState(() => _copied = null);
      _copyNotice('Copied $destination');
    } on Object catch (error, trace) {
      _logger.warning('Regular file copy not confirmed', error, trace);
      if (attempted && mounted && identical(_copied, copied)) {
        setState(() => _copied = null);
      }
      _copyNotice(attempted
          ? 'Copy not confirmed. Refresh before copying again.'
          : 'Cannot review copy. Choose another name or select the source again.');
    } finally {
      _pasteDialogOpen = false;
      if (mounted) {
        if (attempted && _directory == anchor &&
            identical(client, _currentSource())) {
          await _load(reset: true);
        }
        if (mounted) setState(() => _copyBusy = false);
      }
    }
  }

  bool _folderScopeCurrent(MobileRuntimeClient client, int generation, String directory, {required bool copy}) =>
      mounted && _generation == generation && _directory == directory &&
      _verified && !_loading && identical(client, _source) &&
      identical(client, _currentSource()) &&
      (copy ? client.supportsWorkspaceDirectoryCopy : client.supportsWorkspaceDirectoryRelocate) &&
      WorkspacePanelScope.routeIsCurrent(context);

  Future<void> _selectFolderRelocation(
    MobileWorkspaceDirectoryEntry entry, MobileRuntimeClient client,
    {bool rename = false, bool copy = false, bool duplicate = false}
  ) async {
    if (_copyBusy || _pasteDialogOpen || !entry.isDirectory) return;
    final directory = _directory;
    final generation = _generation;
    final standalone = rename || duplicate;
    bool current() => _folderScopeCurrent(client, generation, directory, copy: copy) && _items.contains(entry);
    if (!current()) return;
    setState(() {
      _copyBusy = true;
      if (!standalone) _copied = null;
    });
    _FolderSelection? selected;
    try {
      final review = copy
          ? await client.selectWorkspaceDirectoryCopy(workspaceId: widget.workspaceId, relativePath: entry.relativePath)
          : await client.selectWorkspaceDirectoryRelocation(workspaceId: widget.workspaceId, relativePath: entry.relativePath);
      if (!current()) return;
      if (review.workspaceId != widget.workspaceId ||
          review.relativePath != entry.relativePath || review.destination.isNotEmpty ||
          (copy && review.totalBytes == null)) {
        throw StateError('Folder selection did not match.');
      }
      selected = _FolderSelection(client, review, cut: !copy);
      if (!standalone) {
        setState(() => _copied = selected);
        _copyNotice(copy
            ? 'Folder copied. Open a destination folder and tap Paste here.'
            : 'Folder selected. Open another folder and tap Paste here.');
      }
    } on Object catch (error, trace) {
      _logger.warning('Folder selection unavailable', error, trace);
      _copyNotice('Cannot select this folder. Refresh and try again.');
    } finally {
      if (mounted) setState(() => _copyBusy = false);
    }
    if (standalone && selected != null && current()) {
      await _relocateFolder(selected, rename: rename, duplicate: duplicate);
    }
  }

  Future<void> _relocateFolder(_FolderSelection selected, {bool rename = false, bool duplicate = false}) async {
    final client = selected.source;
    final anchor = _directory;
    final directory = (rename || duplicate) && _projectSearchActive ? _pathParent(selected.relativePath) : anchor;
    final generation = _generation;
    final copy = !selected.cut;
    final standalone = rename || duplicate;
    bool current() => (standalone || identical(_copied, selected)) &&
        _folderScopeCurrent(client, generation, anchor, copy: copy);
    if (_copyBusy || _pasteDialogOpen || !current() ||
        (!standalone && !selected.canPasteInto(directory))) {
      return;
    }
    String? target(String name) {
      try {
        final path = workspaceCopyPath(selected.relativePath, directory, name);
        final folded = path.toLowerCase();
        final original = selected.relativePath.toLowerCase();
        return folded == original || folded.startsWith('$original/') ? null : path;
      } on ArgumentError {
        return null;
      }
    }
    var name = selected.relativePath.split('/').last;
    if (copy && (duplicate || target(name) == null)) {
      name = '$name copy';
    }
    var attempted = false;
    _pasteDialogOpen = true;
    try {
      if (rename || copy) {
        final chosen = await showDialog<String>(
          context: context,
          builder: (dialog) => StatefulBuilder(
            builder: (context, update) => AlertDialog(
              title: MobileText(
                rename
                    ? 'Rename folder'
                    : duplicate
                    ? 'Duplicate folder'
                    : 'Paste folder',
              ),
              scrollable: true,
              content: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  if (copy) ...[
                    MobileText(
                      'From: {path}',
                      values: {'path': '/${selected.relativePath}'},
                    ),
                    MobileText(
                      'To folder: {path}',
                      values: {'path': '/$directory'},
                    ),
                    const SizedBox(height: 12),
                  ],
                  TextFormField(
                    initialValue: name,
                    decoration: InputDecoration(
                      labelText: mobileText(
                        context,
                        rename ? 'New folder name' : 'Copy folder name',
                      ),
                    ),
                    onChanged: (value) => update(() => name = value),
                  ),
                ],
              ),
              actions: [
                TextButton(
                  onPressed: () => Navigator.of(dialog).pop(),
                  child: const MobileText('Cancel'),
                ),
                FilledButton(
                  onPressed: target(name) == null
                      ? null
                      : () => Navigator.of(dialog).pop(name),
                  child: const MobileText('Review'),
                ),
              ],
            ),
          ),
        );
        if (!mounted || chosen == null || !current()) return;
        name = chosen;
      }
      final destination = target(name);
      if (destination == null) return;
      setState(() => _copyBusy = true);
      final review = copy
          ? await client.reviewWorkspaceDirectoryCopy(
              source: selected.selection, destinationDirectory: directory, newName: name)
          : await client.reviewWorkspaceDirectoryRelocation(
              source: selected.selection, destinationDirectory: directory, newName: name);
      if (!mounted || !current()) return;
      if (review.workspaceId != widget.workspaceId ||
          review.relativePath != selected.relativePath || review.destination != destination ||
          review.entryCount != selected.selection.entryCount ||
          (copy && review.totalBytes != selected.selection.totalBytes)) {
        throw StateError('Host reviewed another folder or destination.');
      }
      setState(() => _copyBusy = false);
      final approved = await showDialog<bool>(
        context: context,
        builder: (dialog) => AlertDialog(
          title: MobileText(
            rename
                ? 'Confirm folder rename'
                : copy
                ? 'Confirm folder copy'
                : 'Move cut folder?',
          ),
          scrollable: true,
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const MobileText('From'),
              SelectableText('/${selected.relativePath}'),
              const SizedBox(height: 12),
              const MobileText('To'),
              SelectableText('/$destination'),
              const SizedBox(height: 12),
              Text(
                copy
                    ? '${review.entryCount} entries · ${review.totalBytes} bytes · independent copy, no overwrite'
                    : '${review.entryCount} entries · same filesystem, no overwrite',
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(dialog).pop(false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.of(dialog).pop(true),
              child: MobileText(
                rename
                    ? 'Rename'
                    : copy
                    ? 'Copy'
                    : 'Move',
              ),
            ),
          ],
        ),
      );
      if (!mounted || approved != true || !current()) return;
      attempted = true;
      setState(() => _copyBusy = true);
      _invalidateWorkspace();
      final receipt = copy
          ? await client.copyWorkspaceDirectory(review)
          : await client.relocateWorkspaceDirectory(review);
      if (receipt != destination) {
        throw StateError('Folder operation receipt did not match.');
      }
      if (!current()) return;
      _clearRelocatedClipboard(selected, rename: rename);
      _copyNotice(
        copy ? 'Folder copied to $destination' : 'Folder moved to $destination',
      );
    } on Object catch (error, trace) {
      _logger.warning('Folder operation not confirmed', error, trace);
      if (mounted && (attempted || identical(_copied, selected))) {
        _clearRelocatedClipboard(selected, rename: rename);
      }
      _copyNotice(
        attempted ? 'Folder operation not confirmed. Refresh before retrying.' : 'Folder changed or destination unavailable. Select the folder again.',
      );
    } finally {
      _pasteDialogOpen = false;
      if (mounted) {
        if (attempted &&
            _directory == anchor &&
            identical(client, _currentSource())) {
          await _load(reset: true);
        }
        if (mounted) setState(() => _copyBusy = false);
      }
    }
  }

  void _clearRelocatedClipboard(_FolderSelection selected, {required bool rename}) {
    if (!mounted) return;
    final clipboardPath = _copied?.relativePath.toLowerCase();
    final oldPath = selected.relativePath.toLowerCase();
    if (identical(_copied, selected) || (rename &&
        (clipboardPath == oldPath || (clipboardPath?.startsWith('$oldPath/') ?? false)))) {
      setState(() => _copied = null);
    }
  }


  Future<void> _pasteTextFile() async {
    final copied = _copied;
    if (copied is _BatchClipboard) {
      await _pasteBatch(copied);
      return;
    }
    if (copied is _FolderSelection) {
      await _relocateFolder(copied);
      return;
    }
    if (copied is _RegularCopy) {
      await _pasteRegularCopy(copied);
      return;
    }
    if (copied is _RegularCut) {
      await _pasteRegularFile(copied);
      return;
    }
    if (copied is! _CopiedWorkspaceText || _copyBusy || _pasteDialogOpen) {
      return;
    }
    final client = copied.source;
    final directory = _directory;
    final generation = _generation;
    bool current() =>
        identical(_copied, copied) &&
        _copyScopeCurrent(client, generation, directory, cut: copied.cut);
    if (!current() || !copied.canPasteInto(directory)) return;
    final sourcePath = copied.preview.relativePath;
    final sourceName = sourcePath.split('/').last;
    bool validName(String name) {
      try {
        workspaceCopyPath(sourcePath, directory, name);
        return true;
      } on ArgumentError {
        return false;
      }
    }

    var name = copied.cut || validName(sourceName)
        ? sourceName
        : suggestWorkspaceDuplicateName(sourceName);
    if (!validName(name)) {
      _copyNotice('This destination does not support a portable file name.');
      return;
    }
    _pasteDialogOpen = true;
    var attempted = false;
    try {
      final confirmedName = await showDialog<String>(
        context: context,
        builder: (dialogContext) => StatefulBuilder(
          builder: (context, update) => AlertDialog(
            title: Text(
              copied.cut ? 'Move cut text file?' : 'Paste text file?',
            ),
            scrollable: true,
            content: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                MobileText('From: {path}', values: {'path': '/$sourcePath'}),
                const SizedBox(height: 8),
                MobileText(
                  'To folder: {path}',
                  values: {'path': '/$directory'},
                ),
                const SizedBox(height: 8),
                Text(
                  copied.cut
                      ? 'Move the original file with its current name. The Host checks its original checksum, preserves file metadata, and never overwrites an existing destination. Both folders must be on the same filesystem.'
                      : 'The source is checked again before copying. Existing files will not be overwritten.',
                ),
                const SizedBox(height: 12),
                if (copied.cut)
                  MobileText('Filename: {name}', values: {'name': sourceName})
                else
                  TextFormField(
                    initialValue: name,
                    decoration: InputDecoration(
                      labelText: mobileText(context, 'Paste filename'),
                      border: OutlineInputBorder(),
                    ),
                    onChanged: (value) => update(() => name = value),
                  ),
              ],
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.of(dialogContext).pop(),
                child: const MobileText('Cancel'),
              ),
              FilledButton(
                onPressed: validName(name)
                    ? () => Navigator.of(dialogContext).pop(name)
                    : null,
                child: MobileText(copied.cut ? 'Move' : 'Paste'),
              ),
            ],
          ),
        ),
      );
      if (confirmedName == null || !mounted) return;
      if (!current()) {
        _copyNotice(
          'Connection or destination changed. Review the folder again.',
        );
        return;
      }
      setState(() => _copyBusy = true);
      final String destination;
      if (copied.cut) {
        destination = await moveReviewedWorkspaceText(
          observed: copied.preview,
          destinationDirectory: directory,
          scopeCurrent: current,
          move: (path, targetDirectory, sha256) {
            if (!current()) {
              throw StateError('Connection or destination changed.');
            }
            attempted = true;
            _invalidateWorkspace();
            return client.moveWorkspaceText(
              workspaceId: widget.workspaceId,
              relativePath: path,
              destinationDirectory: targetDirectory,
              expectedSha256: sha256,
            );
          },
        );
      } else {
        final receipt = await duplicateReviewedWorkspaceText(
          observed: copied.preview,
          newName: confirmedName,
          destinationDirectory: directory,
          scopeCurrent: current,
          reread: () => _readCopySource(client, sourcePath, current),
          create: (path, text) {
            if (!current()) {
              throw StateError('Connection or destination changed.');
            }
            attempted = true;
            _invalidateWorkspace();
            return client.createWorkspaceText(
              workspaceId: widget.workspaceId,
              relativePath: path,
              text: text,
            );
          },
        );
        destination = receipt.relativePath;
      }
      if (!mounted || !current()) return;
      // Consume one selection after a confirmed paste or move.
      setState(() => _copied = null);
      _copyNotice(copied.cut ? 'Moved $destination' : 'Pasted $destination');
    } on MobileRuntimeConflictException catch (error, trace) {
      _logger.warning('Explorer paste conflict', error, trace);
      if (copied.cut) {
        if (mounted && identical(_copied, copied)) {
          setState(() => _copied = null);
        }
        _copyNotice(
          'Source changed or destination already exists. Refresh and cut the file again.',
        );
      } else {
        _copyNotice('Destination already exists. Choose another filename.');
      }
    } on Object catch (error, trace) {
      _logger.warning('Explorer paste not confirmed', error, trace);
      if (mounted && identical(_copied, copied)) setState(() => _copied = null);
      _copyNotice(
        copied.cut
            ? (attempted
                  ? 'Move not confirmed. Refresh before cutting again.'
                  : 'Source changed or unavailable. Cut the file again.')
            : (attempted
                  ? 'Paste not confirmed. Refresh before copying again.'
                  : 'Source changed or unavailable. Copy the file again.'),
      );
    } finally {
      _pasteDialogOpen = false;
      if (mounted) {
        if (attempted &&
            _directory == directory &&
            identical(client, _currentSource())) {
          await _load(reset: true);
        }
        if (mounted) setState(() => _copyBusy = false);
      }
    }
  }

  Future<void> _createTextFile({String? directory}) async {
    if (_copyBusy) return;
    final path = await Navigator.of(context).push<String>(
      MaterialPageRoute<String>(
        builder: (_) => WorkspaceTextCreateScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          directory: directory ?? _directory,
        ),
      ),
    );
    if (!mounted || path == null) return;
    _invalidateWorkspace();
    await _load(reset: true);
    if (!mounted) return;
    await _openFile(path);
  }

  Future<void> _loadProjectSearch({required bool reset, bool fresh = false,
      bool retainVisible = false}) async {
    final generation = reset ? ++_generation : _generation;
    final query = _searchQuery;
    final hidden = _showHidden;
    final retain = reset && retainVisible && identical(_source, _currentSource());
    final retainedOffset = retain && _scroll.hasClients ? _scroll.offset : 0.0;
    bool active() => mounted && generation == _generation &&
        query == _searchQuery && hidden == _showHidden;
    setState(() {
      _loading = reset;
      _searchPageLoading = !reset;
      _error = null;
      _requiresFullRefresh = false;
      if (reset) {
        _dropFilenameSearch();
        _thumbnails?.dispose();
        _thumbnails = null;
        _source = _currentSource();
        _filenamePreview = fresh ? const [] : _cachedFilenames(query, _source);
        if (!retain) _items = [];
        _selectedPaths.clear();
        _selecting = false;
        _verified = false;
        _hasMore = false;
      }
    });
    if (reset && !retain) _restoreScroll(generation, 0);
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!active() || !identical(client, _currentSource())) return;
      if (!reset && !identical(client, _source)) {
        unawaited(_load(reset: true));
        return;
      }
      _source = client;
      bool current() => active() && identical(client, _currentSource());
      final List<MobileWorkspaceDirectoryEntry> page;
      final bool more;
      if (_remoteFilenameSearch != null ||
          (_filenameSearch == null && client.supportsWorkspaceFilenameCursor &&
              (!fresh || client.supportsWorkspaceFilenameRefresh))) {
        final search = _remoteFilenameSearch ??= MobileWorkspaceFilenameCursorSearch(
          client: client, workspaceId: widget.workspaceId,
          query: query, showHidden: hidden, fresh: fresh,
        );
        page = await search.next(isCurrent: current);
        more = search.hasMore;
      } else {
        final search = _filenameSearch ??= MobileWorkspaceFilenameSearch(
          query,
          cache: fresh ? null : _cache.filenames.session(_filenameScope, client),
          read: (directory, offset, limit) => client.listWorkspaceDirectory(
            workspaceId: widget.workspaceId, relativePath: directory,
            offset: offset, limit: limit, showHidden: hidden,
          ),
        );
        page = await search.next(isCurrent: current);
        more = search.hasMore;
      }
      if (!current()) return;
      setState(() {
        _items = reset ? [...page] : [..._items, ...page];
        _verified = !_pendingPanelRefresh;
        _hasMore = more;
        if (_items.isNotEmpty || !_hasMore) _filenamePreview = const [];
      });
      if (retain) _restoreScroll(generation, retainedOffset);
    } on Object catch (error, trace) {
      _logger.warning('Workspace filename search failed', error, trace);
      if (active()) {
        _invalidateFilenameCache();
        setState(() {
          _error = error.toString();
          _requiresFullRefresh = true;
          _hasMore = _remoteFilenameSearch?.hasMore ?? _filenameSearch?.hasMore ?? false;
        });
      }
    } finally {
      if (active()) {
        setState(() {
          _loading = false;
          _searchPageLoading = false;
        });
        if (_hasMore && _error == null) {
          WidgetsBinding.instance.addPostFrameCallback((_) {
            if (active() && WorkspacePanelScope.routeIsCurrent(context)) {
              _onScroll();
            }
          });
        }
      }
    }
  }

  Future<void> _load({required bool reset, bool fallbackToRoot = false,
      bool freshFilenameSearch = false, bool retainVisible = false}) async {
    if (!_placesReady || _nameFilterPending ||
        (!reset && (_loading || _searchPageLoading || !_verified || !_hasMore))) {
      return;
    }
    if (_projectSearchActive) {
      if (_validFilenameQuery(_searchQuery)) {
        await _loadProjectSearch(reset: reset, fresh: freshFilenameSearch, retainVisible: retainVisible);
      }
      return;
    }
    final generation = ++_generation;
    if (reset) {
      _thumbnails?.dispose();
      _thumbnails = null;
    }
    final scope = _scope;
    final current = _currentSource();
    final requestedView = _view;
    final cacheAllowed = _usesDefaultCache;
    final previous = reset && cacheAllowed ? _cache.directory(scope, current) : null;
    final retain = reset && retainVisible && current != null && identical(_source, current);
    final restoreOffset = retain && _scroll.hasClients ? _scroll.offset : previous?.offset ?? 0.0;
    final desiredCount = retain ? _items.length.clamp(0, MobileWorkspaceBrowseCache.maxDirectoryEntries) : previous?.entries.length ?? 0;
    final items = reset ? <MobileWorkspaceDirectoryEntry>[] : [..._items];
    final paths = {for (final entry in items) entry.relativePath};
    var offset = reset ? 0 : _nextOffset;
    bool currentRequest() => mounted && generation == _generation;
    setState(() {
      _loading = true;
      _error = null;
      _requiresFullRefresh = false;
      if (reset) {
        _selecting = false;
        _selectedPaths.clear();
        _verified = false;
        _source = current;
        if (!retain) _items = previous == null ? [] : [...previous.entries];
        _nextOffset = 0;
        _hasMore = false;
      }
    });
    if (reset && !retain) _restoreScroll(generation, restoreOffset);
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!currentRequest()) return;
      if (!reset && !identical(client, _source)) {
        unawaited(_load(reset: true));
        return;
      }
      if (!requestedView.isDefault && !client.supportsWorkspaceDirectoryView) {
        setState(() => _view = const MobileWorkspaceDirectoryView());
        _copyNotice('This Host does not support folder sorting and filters. Reset to the default view.');
        await _load(reset: true, fallbackToRoot: fallbackToRoot);
        return;
      }
      _source = client;
      final filenameCache = _cache.filenames.session(
        (scope.$1, scope.$2, scope.$4), client,
      );
      bool more;
      do {
        final result = await client.listWorkspaceDirectory(
          workspaceId: scope.$2,
          relativePath: scope.$3,
          offset: offset,
          limit: 100,
          showHidden: scope.$4,
          view: requestedView.isDefault ? null : requestedView,
        );
        if (!currentRequest() || !identical(client, _currentSource())) return;
        if (result.items.length > 100 ||
            result.nextOffset < offset ||
            (result.hasMore &&
                (result.nextOffset <= offset || result.items.isEmpty)) ||
            result.items.any(
              (entry) =>
                  entry.relativePath.isEmpty ||
                  !requestedView.matchesEntry(entry) ||
                  !paths.add(entry.relativePath),
            )) {
          throw const FormatException(
            'Folder listing changed. Refresh to retry.',
          );
        }
        items.addAll(result.items);
        offset = result.nextOffset;
        more = result.hasMore;
      } while (reset && more && items.length < desiredCount);
      if (!currentRequest() || !identical(client, _currentSource())) return;
      final savedOffset = reset
          ? restoreOffset
          : (_scroll.hasClients ? _scroll.offset : 0.0);
      if (cacheAllowed) {
        _cache.recordDirectory(scope, client, items, savedOffset);
      }
      if (reset && requestedView.isDefault && !more) {
        filenameCache.record(scope.$3, items);
      }
      setState(() {
        _source = client;
        _items = items;
        _verified = !_pendingPanelRefresh;
        _nextOffset = offset;
        _hasMore = more;
      });
      if (reset) {
        _restoreScroll(generation, savedOffset);
        unawaited(_recordVerifiedDirectory(scope.$3));
      }
    } on Object catch (error, trace) {
      _logger.warning('Workspace directory listing failed', error, trace);
      if (currentRequest() && reset && fallbackToRoot && scope.$3.isNotEmpty &&
          _source != null && identical(_source, _currentSource())) {
        // A saved directory may have moved, been deleted or become inaccessible.
        // Only the freshly verified root becomes the new last location.
        _directory = '';
        await _load(reset: true);
        if (mounted && _directory.isEmpty && _verified) {
          _copyNotice('Saved folder unavailable. Opened workspace root.');
        }
        return;
      }
      if (currentRequest()) {
        setState(() {
          if (reset) {
            if (!retain) _items = [];
            _verified = false;
          }
          _error = error.toString();
          _requiresFullRefresh = reset || error is FormatException;
        });
      }
    } finally {
      if (currentRequest()) setState(() => _loading = false);
    }
  }

  Future<void> _createFolder() async {
    final client = _currentSource();
    if (_creatingFolder ||
        _loading ||
        !_verified ||
        client == null ||
        !identical(client, _source) ||
        !client.supportsWorkspaceDirectoryCreate) {
      return;
    }
    final directory = _directory;
    final generation = _generation;
    var attempted = false;
    setState(() => _creatingFolder = true);
    try {
      final created = await showMobileCreateFolderDialog(
        context,
        directory: directory,
        create: (name) async {
          if (!mounted ||
              !_verified ||
              generation != _generation ||
              !identical(client, _currentSource()) ||
              _directory != directory) {
            throw StateError(
              'Connection or folder changed. Close and reopen this dialog.',
            );
          }
          attempted = true;
          _cache.invalidateWorkspace(widget.hostId, widget.workspaceId);
          final path = await client.createWorkspaceDirectory(
            workspaceId: widget.workspaceId,
            relativeDirectory: directory,
            name: name,
          );
          final expected = directory.isEmpty ? name : '$directory/$name';
          if (path != expected) {
            throw StateError(
              'Unexpected folder response. Refresh to check the host.',
            );
          }
          return path;
        },
      );
      if (!mounted) return;
      if (attempted && _directory == directory) {
        await _load(reset: true);
      }
      if (created != null && mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: MobileText(
              'Folder created: {path}',
              values: {'path': created},
            ),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _creatingFolder = false);
    }
  }

  Future<void> _uploadFromDevice() async {
    final client = _source;
    final directory = _directory;
    final generation = _generation;
    if (client == null || !client.supportsWorkspaceUpload || _loading ||
        _copyBusy || _pasteDialogOpen || _selecting ||
        !validWorkspaceDirectoryPlace(directory)) {
      return;
    }
    bool current() => mounted && _verified && generation == _generation &&
        directory == _directory && identical(client, _source) &&
        identical(client, _currentSource());
    if (!current()) return;
    var attempted = false;
    setState(() => _pasteDialogOpen = true);
    try {
      await Navigator.of(context).push<void>(
        MaterialPageRoute(builder: (_) => WorkspaceFileUploadScreen(
          hostId: widget.hostId, workspaceId: widget.workspaceId,
          directory: directory, client: client, isCurrent: current,
          onCommitAttempted: () {
            attempted = true;
            _cache.invalidateWorkspace(widget.hostId, widget.workspaceId);
          },
        )),
      );
    } finally {
      if (mounted) {
        setState(() => _pasteDialogOpen = false);
        if (attempted && directory == _directory) await _load(reset: true);
      }
    }
  }

  Future<void> _directoryAction(_DirectoryAction action) async {
    if (_copyBusy || !_placesReady || _pasteDialogOpen) return;
    switch (action) {
      case _DirectoryAction.close:
        final panel = WorkspacePanelScope.maybeOf(context);
        if (panel != null) {
          panel.onClose();
        } else if (Navigator.of(context).canPop()) {
          Navigator.of(context).pop();
        }
      case _DirectoryAction.createText:
        await _createTextFile();
      case _DirectoryAction.upload:
        await _uploadFromDevice();
      case _DirectoryAction.createFolder:
        await _createFolder();
      case _DirectoryAction.select:
        _beginSelection();
      case _DirectoryAction.hidden:
        _saveScroll();
        _showHidden = !_showHidden;
        await _load(reset: true);
      case _DirectoryAction.refresh:
        _invalidateFilenameCache();
        await _load(reset: true, freshFilenameSearch: true);
      case _DirectoryAction.recovery:
        final client = _currentSource();
        if (!_verified ||
            client == null ||
            !identical(client, _source) ||
            (!client.supportsWorkspaceTextTrash && !client.supportsWorkspaceNativeTrash)) {
          return;
        }
        await Navigator.of(context).push<void>(
          MaterialPageRoute<void>(
            builder: (_) => WorkspaceTrashScreen(
              hostId: widget.hostId,
              workspaceId: widget.workspaceId,
            ),
          ),
        );
        if (mounted) {
          _invalidateWorkspace();
          await _load(reset: true);
        }
    }
  }

  void _activateDirectoryEntry(MobileWorkspaceDirectoryEntry entry) {
    if (_selecting) {
      _toggleSelection(entry);
    } else if (entry.isDirectory) {
      _navigate(entry.relativePath);
    } else {
      unawaited(_openExplorerFile(entry));
    }
  }

  Future<void> _chooseZipAction(
    List<MobileWorkspaceDirectoryEntry> entries, MobileRuntimeClient client,
    int generation, bool canExport, bool canCreate,
  ) async {
    final roots = List<MobileWorkspaceDirectoryEntry>.unmodifiable(entries);
    if (!canCreate) {
      await _openZip(roots, client, generation, fromSelection: true);
      return;
    }
    if (!canExport) {
      await _openHostZip(roots, client, generation, fromSelection: true);
      return;
    }
    final create = await showModalBottomSheet<bool>(
      context: context,
      useSafeArea: true,
      showDragHandle: true,
      builder: (sheet) => Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          ListTile(
            leading: const Icon(Icons.folder_zip_outlined),
            title: const MobileText('Create ZIP on Host'),
            subtitle: const MobileText('Save an archive in the workspace'),
            onTap: () => Navigator.of(sheet).pop(true),
          ),
          ListTile(
            leading: const Icon(Icons.file_download_outlined),
            title: const MobileText('Export ZIP to device'),
            subtitle: const MobileText('Download and share a ZIP'),
            onTap: () => Navigator.of(sheet).pop(false),
          ),
        ],
      ),
    );
    if (!mounted || create == null) return;
    if (create) {
      await _openHostZip(roots, client, generation, fromSelection: true);
    } else {
      await _openZip(roots, client, generation, fromSelection: true);
    }
  }

  Future<void> _openHostZip(
    List<MobileWorkspaceDirectoryEntry> entries, MobileRuntimeClient client,
    int generation, {bool fromSelection = false}
  ) async {
    final anchor = _directory;
    final directory = _selectionParent(entries);
    final hidden = _showHidden;
    final roots = List<MobileWorkspaceDirectoryEntry>.unmodifiable(entries);
    bool current() => mounted && generation == _generation && _verified &&
        anchor == _directory && hidden == _showHidden &&
        identical(client, _source) && identical(client, _currentSource()) &&
        roots.every(_items.contains) &&
        (!fromSelection || (_selecting && _selectedPaths.length == roots.length &&
          roots.every((entry) => _selectedPaths.contains(entry.relativePath))));
    if (!current() || !client.supportsWorkspaceZipCreate ||
        !canCreateWorkspaceZipSelection(directory, roots, hidden)) {
      return;
    }
    final selection = WorkspaceZipCreateSelection(directory: directory, roots: roots, showHidden: hidden);
    var attempted = false;
    setState(() => _pasteDialogOpen = true);
    try {
      await Navigator.of(context).push<void>(MaterialPageRoute(builder: (_) => WorkspaceZipCreateScreen(
        hostId: widget.hostId, workspaceId: widget.workspaceId, client: client, selection: selection,
        isCurrent: current, onMutationAttempted: () {
          attempted = true;
          _cache.invalidateWorkspace(widget.hostId, widget.workspaceId);
        },
      )));
    } finally {
      if (mounted) {
        setState(() => _pasteDialogOpen = false);
        if (attempted && anchor == _directory) await _load(reset: true);
      }
    }
  }

  Future<void> _openZip(
    List<MobileWorkspaceDirectoryEntry> entries,
    MobileRuntimeClient client,
    int generation, {
    bool fromSelection = false,
  }) async {
    final anchor = _directory;
    final directory = _selectionParent(entries);
    final showHidden = _showHidden;
    final roots = List<MobileWorkspaceDirectoryEntry>.unmodifiable(entries);
    bool current() =>
        mounted &&
        generation == _generation &&
        _verified &&
        anchor == _directory &&
        showHidden == _showHidden &&
        identical(client, _source) &&
        identical(client, _currentSource()) &&
        roots.every(_items.contains) &&
        (!fromSelection ||
            (_selecting &&
                _selectedPaths.length == roots.length &&
                roots.every(
                  (entry) => _selectedPaths.contains(entry.relativePath),
                )));
    if (!current() ||
        !supportsWorkspaceFileHandoff ||
        !client.supportsWorkspaceDirectoryBrowse ||
        !canZipWorkspaceSelection(directory, roots, showHidden)) {
      return;
    }
    final selection = WorkspaceZipSelection(
      directory: directory,
      roots: roots,
      showHidden: showHidden,
    );
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceFileExportScreen.zip(
          hostId: widget.hostId,
          selection: selection,
          isCurrent: current,
          list: (path, offset, limit, hidden) {
            if (!current() ||
                hidden != showHidden ||
                (path != directory &&
                    !roots.any(
                      (root) =>
                          root.isDirectory &&
                          (path == root.relativePath ||
                              path.startsWith('${root.relativePath}/')),
                    ))) {
              throw StateError('ZIP listing scope changed.');
            }
            return client.listWorkspaceDirectory(
              workspaceId: widget.workspaceId,
              relativePath: path,
              offset: offset,
              limit: limit,
              showHidden: hidden,
            );
          },
          read: (path, offset, length) {
            if (!current() ||
                !roots.any(
                  (root) => root.isDirectory
                      ? path.startsWith('${root.relativePath}/')
                      : path == root.relativePath,
                )) {
              throw StateError('ZIP file scope changed.');
            }
            return client.readWorkspaceFile(
              workspaceId: widget.workspaceId,
              relativePath: path,
              offset: offset,
              length: length,
            );
          },
        ),
      ),
    );
  }

  Future<void> _openExport(
    MobileWorkspaceDirectoryEntry entry,
    MobileRuntimeClient client,
    int generation,
  ) async {
    bool current() =>
        mounted &&
        generation == _generation &&
        _verified &&
        _items.contains(entry) &&
        identical(client, _source) &&
        identical(client, _currentSource()) &&
        _directImageEntry(entry);
    if (!current() ||
        !supportsWorkspaceFileHandoff ||
        !canExportWorkspaceEntry(entry)) {
      return;
    }
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceFileExportScreen(
          hostId: widget.hostId,
          entry: entry,
          isCurrent: current,
          read: (path, offset, length) {
            if (!current() || path != entry.relativePath) {
              throw StateError('File export scope changed.');
            }
            return client.readWorkspaceFile(
              workspaceId: widget.workspaceId,
              relativePath: path,
              offset: offset,
              length: length,
            );
          },
        ),
      ),
    );
  }

  Future<void> _openExplorerFile(MobileWorkspaceDirectoryEntry entry) async {
    final client = _source;
    final generation = _generation;
    bool current() =>
        mounted &&
        generation == _generation &&
        _verified &&
        _items.contains(entry) &&
        identical(client, _source) &&
        identical(client, _currentSource());
    if (current() &&
        client != null &&
        _directImageEntry(entry) &&
        canInspectWorkspaceZip(entry) &&
        client.supportsWorkspaceZip) {
      var attempted = false;
      final directory = _directory;
      setState(() => _pasteDialogOpen = true);
      try {
        await Navigator.of(context).push<void>(
          MaterialPageRoute(
            builder: (_) => WorkspaceZipPreviewScreen(
              hostId: widget.hostId,
              workspaceId: widget.workspaceId,
              entry: entry,
              client: client,
              isCurrent: current,
              onExport:
                  supportsWorkspaceFileHandoff && canExportWorkspaceEntry(entry)
                  ? () => _openExport(entry, client, generation)
                  : null,
              onMutationAttempted: () {
                attempted = true;
                _cache.invalidateWorkspace(widget.hostId, widget.workspaceId);
              },
            ),
          ),
        );
      } finally {
        if (mounted) {
          setState(() => _pasteDialogOpen = false);
          if (attempted && directory == _directory) await _load(reset: true);
        }
      }
      return;
    }
    if (current() && client != null && _directImageEntry(entry) &&
        WorkspaceMediaFormat.forPath(entry.relativePath) != null) {
      await Navigator.of(context).push<void>(
        MaterialPageRoute(builder: (_) => WorkspaceMediaPreviewScreen(
          hostId: widget.hostId, entry: entry, isCurrent: current,
          onExport: supportsWorkspaceFileHandoff && canExportWorkspaceEntry(entry)
              ? () => _openExport(entry, client, generation) : null,
          read: (path, offset, length) {
            if (!current() || path != entry.relativePath) {
              throw StateError('Media preview scope changed.');
            }
            return client.readWorkspaceFile(
              workspaceId: widget.workspaceId, relativePath: path,
              offset: offset, length: length,
            );
          },
        )),
      );
      return;
    }
    if (!current() || client == null || !_directImageEntry(entry) ||
        !isWorkspaceRasterImage(entry.relativePath) ||
        !client.supportsWorkspaceImagePreview ||
        entry.sizeBytes <= maxMobileWorkspaceImagePreviewBytes ||
        entry.sizeBytes > maxHostImagePreviewSourceBytes) {
      if (current()) await _openFile(entry.relativePath);
      return;
    }
    await Navigator.of(context).push<void>(
      MaterialPageRoute(builder: (_) => WorkspaceHostImagePreviewScreen(
        hostId: widget.hostId, entry: entry, isCurrent: current,
        onExport: supportsWorkspaceFileHandoff && canExportWorkspaceEntry(entry)
            ? () => _openExport(entry, client, generation) : null,
        preview: (item, edge) {
          if (!current() || !identical(item, entry)) {
            throw StateError('Image preview scope changed.');
          }
          return client.previewWorkspaceImage(workspaceId: widget.workspaceId, entry: entry, maxEdge: edge);
        },
      )),
    );
  }

  String? _entryDetails(MobileWorkspaceDirectoryEntry entry) {
    final details = <String>[
      if (!entry.isDirectory) mobileFileSizeLabel(entry.sizeBytes),
      if (entry.modifiedAtMs case final timestamp?)
        if (_view.sort == MobileWorkspaceDirectorySort.modified)
          MaterialLocalizations.of(context)
              .formatShortDate(DateTime.fromMillisecondsSinceEpoch(timestamp)),
    ];
    return details.isEmpty ? null : details.join(' · ');
  }

  Widget _entryMenu(MobileWorkspaceDirectoryEntry entry, bool verified) =>
      IconButton(
        tooltip: mobileText(context, 'Actions for {name}', {
          'name': entry.name,
        }),
        icon: const Icon(Icons.more_vert),
        onPressed: verified && !_loading && !_copyBusy && !_pasteDialogOpen
            ? () => _entryActions(entry)
            : null,
      );

  Widget _listEntry(MobileWorkspaceDirectoryEntry entry, bool verified) {
    final compact =
        _display == MobileExplorerDisplayMode.compact && !_selecting;
    final details = _projectSearchActive
        ? entry.relativePath
        : compact
        ? null
        : _entryDetails(entry);
    final icon = entry.isDirectory
        ? Icons.folder_outlined
        : workspaceFileIcon(entry.relativePath);
    if (!_selecting && WorkspacePanelScope.maybeOf(context) != null) {
      return _panelEntry(entry, verified, icon: icon, details: details);
    }
    return ListTile(
      key: ValueKey<String>(entry.relativePath),
      selected: _selecting && _selectedPaths.contains(entry.relativePath),
      dense: compact,
      visualDensity: compact ? VisualDensity.compact : null,
      leading: _selecting
          ? Checkbox(
              value: _selectedPaths.contains(entry.relativePath),
              onChanged:
                  verified && !_loading && !_copyBusy && !_pasteDialogOpen
                  ? (_) => _toggleSelection(entry)
                  : null,
              semanticLabel: mobileText(context, 'Select {name}', {
                'name': entry.name,
              }),
            )
          : Icon(icon),
      title: Text(entry.name, maxLines: 1, overflow: TextOverflow.ellipsis),
      subtitle: details == null ? null : Text(details),
      trailing: _selecting ? Icon(icon) : _entryMenu(entry, verified),
      onLongPress: verified && !_loading && !_copyBusy && !_pasteDialogOpen
          ? () => _selecting ? _toggleSelection(entry) : _entryActions(entry)
          : null,
      onTap: verified && !_copyBusy && !_pasteDialogOpen
          ? () => _activateDirectoryEntry(entry)
          : null,
    );
  }

  /// One line per file, so the panel shows about twice as many.
  Widget _panelEntry(
    MobileWorkspaceDirectoryEntry entry,
    bool verified, {
    required IconData icon,
    required String? details,
  }) {
    final enabled = verified && !_copyBusy && !_pasteDialogOpen;
    final muted = Theme.of(context).textTheme.bodySmall
        ?.copyWith(color: AleraTokens.foregroundMuted);
    final path = _projectSearchActive ? details : null;
    return ListTile(
      key: ValueKey<String>(entry.relativePath),
      minTileHeight: AleraTokens.space32 + AleraTokens.space12,
      minVerticalPadding: AleraTokens.space4,
      minLeadingWidth: 0,
      horizontalTitleGap: AleraTokens.space12,
      contentPadding: const EdgeInsets.only(left: AleraTokens.space12),
      leading: Icon(icon, size: AleraTokens.space20),
      title: Text(entry.name, maxLines: 1, overflow: TextOverflow.ellipsis),
      subtitle: path == null
          ? null
          : Text(
              path,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: muted,
            ),
      trailing: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (path == null && details != null) Text(details, style: muted),
          _entryMenu(entry, verified),
        ],
      ),
      onLongPress: enabled && !_loading ? () => _entryActions(entry) : null,
      onTap: enabled ? () => _activateDirectoryEntry(entry) : null,
    );
  }

  bool _directImageEntry(MobileWorkspaceDirectoryEntry entry) =>
      !entry.isDirectory &&
      isSafeMobileWorkspaceFileName(entry.name) &&
      entry.relativePath == _childPath(_entryParent(entry), entry.name) &&
      (!_projectSearchActive || _items.contains(entry)) &&
      validWorkspaceDirectoryPlace(entry.relativePath);

  Future<MobileWorkspaceFileRange> _readImageRange(
    MobileRuntimeClient client,
    String path,
    int offset,
    int length,
  ) => client.readWorkspaceFile(
    workspaceId: widget.workspaceId,
    relativePath: path,
    offset: offset,
    length: length,
  );

  Future<MobileWorkspaceThumbnail?>? _gridThumbnail(
    MobileWorkspaceDirectoryEntry entry,
    bool verified,
  ) {
    final client = _source;
    if (!verified ||
        client == null ||
        !_directImageEntry(entry) ||
        (!isWorkspaceRasterImage(entry.relativePath) &&
            !(client.supportsWorkspaceMediaPreview &&
                canRequestWorkspaceMediaPreview(entry, 192)))) {
      return null;
    }
    final directory = _directory;
    final loader = _thumbnails ??= MobileWorkspaceThumbnailLoader(
      read: (path, offset, length) =>
          _readImageRange(client, path, offset, length),
      hostPreview: client.supportsWorkspaceImagePreview
          ? (item, edge) => client.previewWorkspaceImage(
              workspaceId: widget.workspaceId,
              entry: item,
              maxEdge: edge,
            )
          : null,
      hostMediaPreview: client.supportsWorkspaceMediaPreview
          ? (item, edge) => client.previewWorkspaceMedia(
              workspaceId: widget.workspaceId,
              entry: item,
              maxEdge: edge,
            )
          : null,
      isCurrent: () =>
          mounted &&
          _verified &&
          directory == _directory &&
          identical(client, _source) &&
          identical(client, _currentSource()),
    );
    return loader.request(entry);
  }

  Future<void> _openNestedGitScope(
    MobileWorkspaceDirectoryEntry entry,
    MobileRuntimeClient client,
    int generation,
  ) async {
    final directory = _directory;
    final hidden = _showHidden;
    bool current() =>
        mounted &&
        generation == _generation &&
        _verified &&
        directory == _directory &&
        hidden == _showHidden &&
        _items.contains(entry) &&
        identical(client, _source) &&
        identical(client, _currentSource());
    if (!current() ||
        _copyBusy ||
        _pasteDialogOpen ||
        !client.supportsNestedGitScope ||
        !canInspectNestedGitRoot(entry)) {
      return;
    }
    setState(() => _pasteDialogOpen = true);
    try {
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => WorkspaceNestedGitScopeScreen(
            hostId: widget.hostId,
            workspaceId: widget.workspaceId,
            workspaceName: widget.workspaceName,
            gitRoot: entry.relativePath,
            client: client,
            isCurrent: current,
            onVerified: (scope) {
              if (current()) unawaited(_rememberNestedGit(scope.gitRoot));
            },
          ),
        ),
      );
    } finally {
      if (mounted) setState(() => _pasteDialogOpen = false);
    }
  }

  Future<void> _rememberNestedGit(String path) async {
    if (!validNestedGitPath(path) ||
        !_placesAvailable ||
        _places.lastNestedGitRoot == path) {
      return;
    }
    await _updatePlaces((places) => places.selectNestedGitRoot(path));
  }

  Future<void> _openSavedNestedGitScope(
    String path,
    MobileRuntimeClient client,
    int generation,
  ) async {
    bool current() =>
        mounted &&
        _generation == generation &&
        _verified &&
        identical(client, _source) &&
        identical(client, _currentSource());
    if (!current() ||
        _copyBusy ||
        _pasteDialogOpen ||
        _selecting ||
        !client.supportsNestedGitScope ||
        !validNestedGitPath(path)) {
      return;
    }
    setState(() => _pasteDialogOpen = true);
    try {
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => WorkspaceNestedGitScopeScreen(
            hostId: widget.hostId,
            workspaceId: widget.workspaceId,
            workspaceName: widget.workspaceName,
            gitRoot: path,
            client: client,
            isCurrent: current,
            onVerified: (scope) {
              if (current()) unawaited(_rememberNestedGit(scope.gitRoot));
            },
          ),
        ),
      );
    } finally {
      if (mounted) setState(() => _pasteDialogOpen = false);
    }
  }

  Future<void> _openDesktopNavigation(
    MobileWorkspaceDirectoryEntry entry,
    MobileRuntimeClient client,
    int generation,
  ) async {
    final directory = _directory;
    final hidden = _showHidden;
    bool current() =>
        mounted &&
        generation == _generation &&
        _verified &&
        directory == _directory &&
        hidden == _showHidden &&
        _items.contains(entry) &&
        identical(client, _source) &&
        identical(client, _currentSource());
    if (!current() ||
        _copyBusy ||
        _pasteDialogOpen ||
        !client.supportsDesktopNavigation ||
        !canNavigateDesktopFile(entry)) {
      return;
    }
    setState(() => _pasteDialogOpen = true);
    try {
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => DesktopFileNavigationScreen(
            hostId: widget.hostId,
            workspaceId: widget.workspaceId,
            entry: entry,
            client: client,
            includeHidden: hidden,
            isCurrent: current,
          ),
        ),
      );
    } finally {
      if (mounted) setState(() => _pasteDialogOpen = false);
    }
  }

  Future<void> _copyAbsolutePath(
    MobileWorkspaceDirectoryEntry entry,
    MobileRuntimeClient client,
    int generation,
  ) async {
    final directory = _directory;
    final hidden = _showHidden;
    bool current() =>
        mounted &&
        generation == _generation &&
        _verified &&
        directory == _directory &&
        hidden == _showHidden &&
        _items.contains(entry) &&
        identical(client, _source) &&
        identical(client, _currentSource());
    if (!current() ||
        _copyBusy ||
        _pasteDialogOpen ||
        !client.supportsWorkspaceEntryDetails ||
        !canInspectWorkspaceEntryDetails(entry)) {
      return;
    }
    setState(() => _copyBusy = true);
    try {
      final details = await client.inspectWorkspaceEntryDetails(
        workspaceId: widget.workspaceId,
        entry: entry,
        includeHidden: hidden,
      );
      if (!current() ||
          details.relativePath != entry.relativePath ||
          details.isDirectory != entry.isDirectory ||
          details.includeHidden != hidden ||
          details.contents != null) {
        return;
      }
      await Clipboard.setData(ClipboardData(text: details.absolutePath));
      if (current()) _copyNotice('Full Host path copied');
    } on Object {
      if (current()) {
        _copyNotice('Host path unavailable. Refresh and try again.');
      }
    } finally {
      if (mounted) setState(() => _copyBusy = false);
    }
  }

  Future<void> _showEntryDetails(
    MobileWorkspaceDirectoryEntry entry,
    MobileRuntimeClient client,
    int generation,
  ) async {
    final hidden = _showHidden;
    bool current() =>
        mounted &&
        generation == _generation &&
        _verified &&
        hidden == _showHidden &&
        _items.contains(entry) &&
        identical(client, _source) &&
        identical(client, _currentSource());
    if (!current()) return;
    _pasteDialogOpen = true;
    WorkspaceFileDetailsAction? action;
    try {
      action = await showDialog<WorkspaceFileDetailsAction>(
        context: context,
        builder: (_) => WorkspaceFileDetailsSheet(
          entry: entry,
          loadHostDetails:
              client.supportsWorkspaceEntryDetails &&
                  canInspectWorkspaceEntryDetails(entry)
              ? (calculateContents) {
                  if (!current()) {
                    throw StateError('Entry details scope changed.');
                  }
                  return client.inspectWorkspaceEntryDetails(
                    workspaceId: widget.workspaceId,
                    entry: entry,
                    includeHidden: hidden,
                    calculateContents: calculateContents,
                  );
                }
              : null,
          includeHidden: hidden,
          canExport:
              supportsWorkspaceFileHandoff &&
              (entry.isDirectory
                  ? canZipWorkspaceSelection(_entryParent(entry), [
                      entry,
                    ], _showHidden)
                  : canExportWorkspaceEntry(entry) && _directImageEntry(entry)),
          read: (path, offset, length) {
            if (!current() ||
                !_directImageEntry(entry) ||
                path != entry.relativePath) {
              throw StateError('File details scope changed.');
            }
            return _readImageRange(client, path, offset, length);
          },
          isCurrent: current,
          hostPreview: client.supportsWorkspaceImagePreview
              ? (item, edge) {
                  if (!current() ||
                      !_directImageEntry(entry) ||
                      !identical(item, entry)) {
                    throw StateError('File details scope changed.');
                  }
                  return client.previewWorkspaceImage(
                    workspaceId: widget.workspaceId,
                    entry: entry,
                    maxEdge: edge,
                  );
                }
              : null,
          hostMediaPreview: client.supportsWorkspaceMediaPreview
              ? (item, edge) {
                  if (!current() ||
                      !_directImageEntry(entry) ||
                      !identical(item, entry)) {
                    throw StateError('Media details scope changed.');
                  }
                  return client.previewWorkspaceMedia(
                    workspaceId: widget.workspaceId,
                    entry: entry,
                    maxEdge: edge,
                  );
                }
              : null,
          thumbnail: _thumbnails?.cached(entry),
        ),
      );
    } finally {
      _pasteDialogOpen = false;
      if (mounted) setState(() {});
    }
    if (!current() || action == null) return;
    switch (action) {
      case WorkspaceFileDetailsAction.open:
        if (entry.isDirectory) {
          _navigate(entry.relativePath);
        } else {
          await _openExplorerFile(entry);
        }
      case WorkspaceFileDetailsAction.copyPath:
        await Clipboard.setData(ClipboardData(text: entry.relativePath));
        if (mounted) _copyNotice('Relative path copied');
      case WorkspaceFileDetailsAction.copyAbsolutePath:
        await _copyAbsolutePath(entry, client, generation);
      case WorkspaceFileDetailsAction.exportFile:
        if (entry.isDirectory) {
          await _openZip([entry], client, generation);
        } else {
          await _openExport(entry, client, generation);
        }
    }
  }

  Widget _gridEntry(MobileWorkspaceDirectoryEntry entry, bool verified) {
    final icon = entry.isDirectory ? Icons.folder_outlined : workspaceFileIcon(entry.relativePath);
    final details = _projectSearchActive ? entry.relativePath : _entryDetails(entry);
    final thumbnail = _gridThumbnail(entry, verified);
    return Card(
      key: ValueKey<String>(entry.relativePath),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: verified && !_copyBusy && !_pasteDialogOpen
            ? () => _activateDirectoryEntry(entry) : null,
        onLongPress: verified && !_loading && !_copyBusy && !_pasteDialogOpen
            ? () => _entryActions(entry) : null,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(8, 2, 4, 8),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                children: [
                  Expanded(child: Align(alignment: Alignment.centerLeft, child: Icon(icon, size: 30))),
                  _entryMenu(entry, verified),
                ],
              ),
              if (thumbnail != null)
                SizedBox(
                  height: 90,
                  child: FutureBuilder<MobileWorkspaceThumbnail?>(
                    future: thumbnail,
                    builder: (context, snapshot) {
                      final result = snapshot.data;
                      final duration = result?.media?.durationMs;
                      final image = result == null || !result.hasImage
                          ? Icon(icon, size: 40)
                          : Image.memory(
                              result.bytes,
                              key: ValueKey(
                                'directory-thumbnail:${entry.relativePath}',
                              ),
                              fit: BoxFit.contain,
                              errorBuilder: (_, _, _) => Icon(icon, size: 40),
                            );
                      if (result?.media == null) return image;
                      return Stack(
                        fit: StackFit.expand,
                        children: [
                          image,
                          if (result!.hasImage)
                            const Center(
                              child: Icon(
                                Icons.play_circle_fill,
                                size: 28,
                                color: Colors.white70,
                              ),
                            ),
                          if (duration != null)
                            Align(
                              alignment: Alignment.bottomRight,
                              child: Container(
                                margin: const EdgeInsets.all(3),
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 5,
                                  vertical: 2,
                                ),
                                decoration: BoxDecoration(
                                  color: Colors.black87,
                                  borderRadius: BorderRadius.circular(4),
                                ),
                                child: Text(
                                  formatWorkspaceMediaDuration(duration),
                                  key: ValueKey(
                                    'directory-duration:${entry.relativePath}',
                                  ),
                                  style: const TextStyle(
                                    color: Colors.white,
                                    fontSize: 11,
                                  ),
                                ),
                              ),
                            ),
                        ],
                      );
                    },
                  ),
                ),
              SizedBox(
                height: 44 * MediaQuery.textScalerOf(context).scale(1),
                child: Text(
                  entry.name,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
              Text(
                details ??
                    (entry.isDirectory ? mobileText(context, 'Folder') : ''),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ],
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    if (_pendingPanelRefresh && !_panelRefreshScheduled &&
        _placesReady && !_loading && !_searchPageLoading && !_nameFilterPending && !_copyBusy && !_pasteDialogOpen && !_showingActions &&
        WorkspacePanelScope.routeIsCurrent(context)) {
      _panelRefreshScheduled = true;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        _panelRefreshScheduled = false;
        if (!mounted || !_pendingPanelRefresh || _loading || _searchPageLoading || _nameFilterPending || _copyBusy ||
            _showingActions || _pasteDialogOpen || !WorkspacePanelScope.routeIsCurrent(context)) {
          return;
        }
        _pendingPanelRefresh = false;
        unawaited(_load(reset: true, freshFilenameSearch: true, retainVisible: true));
      });
    }
    final connectionProvider = hostConnectionControllerProvider(widget.hostId);
    final connection = ref.watch(connectionProvider);
    final client = connection is AsyncData && !connection.isLoading
        ? connection.value
        : null;
    _changeObserver.bind(client, widget.workspaceId,
      active: WorkspacePanelScope.watchIsCurrent(context));
    ref.listen(connectionProvider, (previous, next) {
      if (!_placesReady) return;
      final nextClient = next is AsyncData && !next.isLoading
          ? next.value
          : null;
      if (_copied != null && !identical(nextClient, _copied!.source)) {
        _copied = null;
      }
      if (!identical(nextClient, _source)) {
        _invalidateFilenameCache();
        _dropFilenameSearch();
        _selecting = false;
        _selectedPaths.clear();
      }
      if (nextClient == null) {
        _thumbnails?.dispose();
        _thumbnails = null;
        _verified = false;
        return;
      }
      if ((_source != null &&
              (!identical(nextClient, _source) ||
                  previous?.isLoading == true ||
                  previous?.hasError == true)) ||
          (_source == null && !_loading && _error != null)) {
        unawaited(_load(reset: true));
      }
    });
    final sameSource = client != null && identical(client, _source);
    final pendingName = _nameFilterPending;
    final searching = _projectSearchActive;
    final validName = _validFilenameQuery(_searchQuery);
    final showPreview = sameSource && searching && _items.isEmpty &&
        _filenamePreview.isNotEmpty && _error == null &&
        (pendingName || _loading || _hasMore);
    final verified = sameSource && _verified && !pendingName && !showPreview;
    final items = showPreview ? _filenamePreview :
        sameSource && !pendingName ? _items : <MobileWorkspaceDirectoryEntry>[];
    final canSearchContent = client?.supportsWorkspaceContentSearch == true;
    final canCreate = !searching && verified && client.supportsWorkspaceTextCreate;
    final canCreateFolder = !searching && verified && client.supportsWorkspaceDirectoryCreate;
    final canUpload = !searching && verified && client.supportsWorkspaceUpload;
    final canTrash = verified && (client.supportsWorkspaceTextTrash || client.supportsWorkspaceNativeTrash);
    final copied = _copied;
    final columns = _display == MobileExplorerDisplayMode.grid && !_selecting ? 2 : 1;
    final itemRows = (items.length + columns - 1) ~/ columns;
    final embedded = WorkspacePanelScope.maybeOf(context) != null;
    // The panel bar already has a button for the parent folder.
    final parentRow =
        !embedded && !searching && !_selecting && _directory.isNotEmpty ? 1 : 0;
    return PopScope(
      canPop: !_copyBusy && !_pasteDialogOpen &&
          (embedded || (!_selecting && !searching && _directory.isEmpty)),
      onPopInvokedWithResult: (didPop, _) {
        if (embedded || didPop || _copyBusy || _pasteDialogOpen) return;
        if (_selecting) {
          _exitSelection();
        } else if (searching) {
          _nameFilter.clear();
          _changeNameFilter('');
        } else if (_directory.isNotEmpty) {
          _navigate(_parent);
        }
      },
      child: Scaffold(
        appBar: AppBar(
          automaticallyImplyLeading: !embedded,
          centerTitle: embedded ? false : null,
          toolbarHeight: embedded ? AleraTokens.minTapTarget : null,
          leadingWidth: embedded ? AleraTokens.minTapTarget : null,
          titleSpacing: !embedded
              ? null
              : _selecting || (!searching && _directory.isNotEmpty)
              ? 0
              : AleraTokens.space12,
          titleTextStyle: embedded
              ? Theme.of(context).textTheme.titleSmall
              : null,
          title: Text(
            _selecting
                ? mobileText(context, '{count} selected', {
                    'count': _selectedPaths.length,
                  })
                : searching
                ? mobileText(context, 'Workspace files')
                : _directory.isEmpty
                ? widget.workspaceName
                : _directory.split('/').last,
            overflow: TextOverflow.ellipsis,
          ),
          leading: _selecting
              ? IconButton(
                  tooltip: mobileText(context, 'Exit selection'),
                  onPressed: _copyBusy || _pasteDialogOpen
                      ? null
                      : _exitSelection,
                  icon: const Icon(Icons.close),
                )
              : !searching && _directory.isNotEmpty
              ? IconButton(
                  tooltip: mobileText(context, 'Parent folder'),
                  onPressed: _copyBusy ? null : () => _navigate(_parent),
                  icon: const Icon(Icons.arrow_upward),
                )
              : null,
          actions: <Widget>[
            if (_selecting)
              IconButton(
                tooltip: mobileText(context, 'Select loaded items'),
                onPressed:
                    verified && !_loading && !_copyBusy && !_pasteDialogOpen
                    ? _selectLoadedItems
                    : null,
                icon: const Icon(Icons.select_all),
              )
            else ...[
              IconButton(
                tooltip: mobileText(context, 'Sort and filter'),
                onPressed:
                    _placesReady &&
                        client != null &&
                        !_loading &&
                        !_copyBusy &&
                        !_pasteDialogOpen &&
                        !searching
                    ? _openViewOptions
                    : null,
                icon: Icon(_view.isDefault ? Icons.sort : Icons.filter_list),
              ),
              IconButton(
                tooltip: mobileText(context, 'Folder places'),
                onPressed:
                    !_placesReady ||
                        _loading ||
                        _copyBusy ||
                        _pasteDialogOpen ||
                        _changingFavorite
                    ? null
                    : searching
                    ? null
                    : _openFolderPlaces,
                icon: const Icon(Icons.bookmarks_outlined),
              ),
              if (!embedded)
                IconButton(
                  tooltip: mobileText(context, 'Select items'),
                  onPressed:
                      verified &&
                          !_loading &&
                          !_copyBusy &&
                          !_pasteDialogOpen &&
                          items.isNotEmpty
                      ? () => _beginSelection()
                      : null,
                  icon: const Icon(Icons.checklist),
                ),
              PopupMenuButton<_DirectoryAction>(
                tooltip: mobileText(context, 'Folder actions'),
                enabled:
                    _placesReady &&
                    !_copyBusy &&
                    !_pasteDialogOpen &&
                    !pendingName,
                onSelected: _directoryAction,
                itemBuilder: (_) => [
                  if ((embedded || copied != null) && canCreate)
                    PopupMenuItem(
                      value: _DirectoryAction.createText,
                      enabled: !_loading && !_copyBusy,
                      child: const ListTile(
                        dense: true,
                        leading: Icon(Icons.note_add_outlined),
                        title: MobileText('New text file'),
                      ),
                    ),
                  if (canCreateFolder)
                    PopupMenuItem(
                      value: _DirectoryAction.createFolder,
                      enabled: !_loading && !_creatingFolder,
                      child: const ListTile(
                        dense: true,
                        leading: Icon(Icons.create_new_folder_outlined),
                        title: MobileText('New folder'),
                      ),
                    ),
                  if (canUpload)
                    PopupMenuItem(
                      value: _DirectoryAction.upload,
                      enabled: !_loading && !_copyBusy,
                      child: const ListTile(
                        dense: true,
                        leading: Icon(Icons.upload_file_outlined),
                        title: MobileText('Upload from device'),
                      ),
                    ),
                  if (embedded)
                    PopupMenuItem(
                      value: _DirectoryAction.select,
                      enabled: verified && !_loading && items.isNotEmpty,
                      child: const ListTile(
                        dense: true,
                        leading: Icon(Icons.checklist),
                        title: MobileText('Select items'),
                      ),
                    ),
                  PopupMenuItem(
                    value: _DirectoryAction.hidden,
                    child: ListTile(
                      dense: true,
                      leading: Icon(
                        _showHidden ? Icons.visibility : Icons.visibility_off,
                      ),
                      title: MobileText(
                        _showHidden ? 'Hide hidden files' : 'Show hidden files',
                      ),
                    ),
                  ),
                  const PopupMenuItem(
                    value: _DirectoryAction.refresh,
                    child: ListTile(
                      dense: true,
                      leading: Icon(Icons.refresh),
                      title: MobileText('Refresh Folder'),
                    ),
                  ),
                  if (!embedded)
                    const PopupMenuItem(
                      value: _DirectoryAction.close,
                      child: ListTile(
                        dense: true,
                        leading: Icon(Icons.close),
                        title: MobileText('Close file browser'),
                      ),
                    ),
                  if (canTrash)
                    const PopupMenuItem(
                      value: _DirectoryAction.recovery,
                      child: ListTile(
                        dense: true,
                        leading: Icon(Icons.restore_from_trash_outlined),
                        title: MobileText('Recoverable files'),
                      ),
                    ),
                ],
              ),
            ],
            const WorkspacePanelActions(),
          ],
        ),
        body: SafeArea(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (!_selecting)
                Padding(
                  padding: const EdgeInsets.fromLTRB(12, 4, 12, 4),
                  child: TextField(
                    key: const ValueKey('directory-inline-name-filter'),
                    controller: _nameFilter,
                    enabled:
                        _placesReady &&
                        client?.supportsWorkspaceDirectoryBrowse == true &&
                        !_copyBusy &&
                        !_pasteDialogOpen &&
                        !_showingActions,
                    textInputAction: TextInputAction.done,
                    onChanged: _changeNameFilter,
                    decoration: InputDecoration(
                      isDense: true,
                      border: const OutlineInputBorder(),
                      prefixIcon: const Icon(Icons.search, size: 20),
                      hintText: mobileText(
                        context,
                        'Search workspace filenames',
                      ),
                      errorText: validName
                          ? null
                          : mobileText(context, 'Invalid filename search'),
                      suffixIcon: _nameFilter.text.isEmpty
                          ? null
                          : IconButton(
                              tooltip: mobileText(
                                context,
                                'Clear filename filter',
                              ),
                              onPressed:
                                  _copyBusy ||
                                      _pasteDialogOpen ||
                                      _showingActions
                                  ? null
                                  : () {
                                      _nameFilter.clear();
                                      _changeNameFilter('');
                                    },
                              icon: const Icon(Icons.close, size: 18),
                            ),
                    ),
                  ),
                ),
              if (!_selecting && !searching && !embedded && canSearchContent)
                Padding(
                  padding: const EdgeInsets.fromLTRB(12, 4, 12, 4),
                  child: Wrap(
                    spacing: 8,
                    runSpacing: 4,
                    children: [
                      // Workspace filenames are searched in the inline field.
                      if (!embedded && canSearchContent)
                        OutlinedButton.icon(
                          key: const ValueKey('directory-content-search'),
                          onPressed:
                              !_placesReady || client == null || _copyBusy
                              ? null
                              : _contentSearch,
                          icon: const Icon(Icons.search, size: 18),
                          label: const MobileText('Find text'),
                        ),
                    ],
                  ),
                ),
              if (!_selecting &&
                  !searching &&
                  !(embedded && _directory.isEmpty))
                Row(
                  children: [
                    Expanded(
                      child: MobileDirectoryBreadcrumb(
                        directory: _directory,
                        onNavigate: _navigate,
                      ),
                    ),
                    if (_placesReady &&
                        _placesAvailable &&
                        _directory.isNotEmpty &&
                        validWorkspaceDirectoryPlace(_directory))
                      IconButton(
                        tooltip: mobileText(
                          context,
                          _places.favorites.contains(_directory)
                              ? 'Remove current folder from favorites'
                              : 'Add current folder to favorites',
                        ),
                        icon: Icon(
                          _places.favorites.contains(_directory)
                              ? Icons.star
                              : Icons.star_border,
                        ),
                        onPressed:
                            verified &&
                                !_loading &&
                                !_copyBusy &&
                                !_pasteDialogOpen &&
                                !_changingFavorite
                            ? _toggleFolderFavorite
                            : null,
                      ),
                  ],
                ),
              if (!_placesReady)
                const LinearProgressIndicator(minHeight: AleraTokens.strokeSm),
              if (!_selecting && !searching && !_view.isDefault)
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 12),
                  child: Row(
                    children: [
                      Expanded(
                        child: Text(
                          '${mobileText(context, directorySortLabel(_view.sort))} ${_view.descending ? '↓' : '↑'}'
                          '${_view.hasFilter ? ' · ${mobileText(context, 'Filtered')}' : ''}',
                          key: const ValueKey('directory-view-summary'),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                      if (_view.hasFilter)
                        TextButton(
                          onPressed:
                              _loading ||
                                  _copyBusy ||
                                  _pasteDialogOpen ||
                                  pendingName
                              ? null
                              : _clearFolderFilter,
                          child: const MobileText('Clear filter'),
                        ),
                    ],
                  ),
                ),
              if (searching && !_selecting && !pendingName)
                Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 12,
                    vertical: 4,
                  ),
                  child: Text(
                    showPreview
                        ? mobileText(context, 'Checking cached matches…')
                        : mobileText(context, '{count} matches', {
                                'count': items.length,
                              }) +
                              (_loading || _searchPageLoading
                                  ? ' · ${mobileText(context, 'searching workspace')}'
                                  : _hasMore
                                  ? ' · ${mobileText(context, 'more results available')}'
                                  : '') +
                              ((_filenameSearch?.cachedDirectories ?? 0) > 0
                                  ? ' · ${mobileText(context, 'recent cache')}'
                                  : ''),
                    key: const ValueKey('workspace-filename-search-summary'),
                    style: Theme.of(context).textTheme.labelSmall,
                  ),
                ),
              const Divider(height: 1),
              if (_copyBusy || (pendingName && validName))
                const LinearProgressIndicator(minHeight: AleraTokens.strokeSm),
              if ((_loading && items.isNotEmpty && !verified) || showPreview)
                const LinearProgressIndicator(minHeight: AleraTokens.strokeSm),
              if ((_loading && items.isNotEmpty && !verified) || showPreview)
                Padding(
                  padding: AleraTokens.contentPadding,
                  child: MobileText(
                    showPreview
                        ? 'Checking cached filenames · Read-only'
                        : 'Checking folder… · Cached read-only list',
                    key: const ValueKey('mobile-folder-cache-verifying'),
                    style: Theme.of(context).textTheme.labelSmall,
                  ),
                ),
              Expanded(
                child: RefreshIndicator(
                  onRefresh: () async {
                    if (!_copyBusy && !_pasteDialogOpen && !_selecting && !pendingName) {
                      _invalidateFilenameCache();
                      await _load(reset: true, freshFilenameSearch: true);
                    }
                  },
                  child: ListView.builder(
                    controller: _scroll,
                    physics: const AlwaysScrollableScrollPhysics(),
                    itemCount: parentRow + itemRows + 1,
                    itemBuilder: (context, index) {
                      if (index < parentRow) {
                        return ListTile(
                          leading: const Icon(
                            Icons.drive_folder_upload_outlined,
                          ),
                          title: const Text('..'),
                          onTap: () => _navigate(_parent),
                        );
                      }
                      final row = index - parentRow;
                      if (row < itemRows) {
                        if (columns == 2) {
                          final first = row * columns;
                          return Padding(
                            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
                            child: Row(
                              crossAxisAlignment: CrossAxisAlignment.start,
                              children: [
                                for (var i = first; i < first + 2; i++)
                                  Expanded(
                                    child: i < items.length
                                        ? _gridEntry(items[i], verified)
                                        : const SizedBox.shrink(),
                                  ),
                              ],
                            ),
                          );
                        }
                        final entry = items[row];
                        return _listEntry(entry, verified);
                      }
                      if (pendingName) return const SizedBox.shrink();
                      if (_loading || _searchPageLoading ||
                          (client == null && connection.isLoading)) {
                        return const Padding(
                          padding: AleraTokens.contentPadding,
                          child: Center(child: CircularProgressIndicator()),
                        );
                      }
                      if (_error != null || connection.hasError) {
                        return ListTile(
                          leading: const Icon(Icons.error_outline),
                          title: Text(_error ?? connection.error.toString()),
                          trailing: const Icon(Icons.refresh),
                          onTap: () => _load(
                            reset:
                                !verified || !_hasMore || _requiresFullRefresh,
                          ),
                        );
                      }
                      if (sameSource && _verified && _hasMore) {
                        return ListTile(
                          title: MobileText(
                            searching
                                ? 'Continue searching'
                                : 'Load more files',
                          ),
                          leading: const Icon(Icons.expand_more),
                          onTap: () => _load(reset: false),
                        );
                      }
                      if (verified && items.isEmpty) {
                        return ListTile(
                          title: MobileText(
                            searching
                                ? 'No matching filenames'
                                : _view.hasFilter
                                ? 'No items match the filter'
                                : 'This folder is empty',
                          ),
                        );
                      }
                      return const SizedBox.shrink();
                    },
                  ),
                ),
              ),
            ],
          ),
        ),
        bottomNavigationBar: _selecting
            ? _selectionBar(client, verified)
            : copied != null && identical(copied.source, client)
            ? SafeArea(
                top: false,
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
                  child: Row(
                    children: [
                      Expanded(
                        child: Tooltip(
                          message: copied is _BatchClipboard
                              ? copied.entries
                                    .map((entry) => entry.relativePath)
                                    .join('\n')
                              : copied.relativePath,
                          child: Text(
                            copied is _BatchClipboard
                                ? mobileText(
                                    context,
                                    '{action}: {count} items',
                                    {
                                      'action': mobileText(
                                        context,
                                        copied.cut ? 'Cut' : 'Copied',
                                      ),
                                      'count': copied.entries.length,
                                    },
                                  )
                                : mobileText(context, '{action}: {name}', {
                                    'action': mobileText(
                                      context,
                                      copied.cut ? 'Cut' : 'Copied',
                                    ),
                                    'name': copied.relativePath.split('/').last,
                                  }),
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            key: const ValueKey('workspace-copy-source'),
                          ),
                        ),
                      ),
                      IconButton(
                        tooltip: mobileText(
                          context,
                          copied is _BatchClipboard
                              ? 'Clear batch clipboard'
                              : copied.cut
                              ? (copied is _FolderSelection
                                    ? 'Clear cut folder'
                                    : 'Clear cut file')
                              : (copied is _FolderSelection
                                    ? 'Clear copied folder'
                                    : 'Clear copied file'),
                        ),
                        onPressed: _copyBusy
                            ? null
                            : () => setState(() => _copied = null),
                        icon: const Icon(Icons.close),
                      ),
                      Tooltip(
                        message: mobileText(
                          context,
                          copied.cut && !copied.canPasteInto(_directory)
                              ? 'Choose a different destination folder'
                              : 'Paste into this folder',
                        ),
                        child: FilledButton.icon(
                          onPressed:
                              verified &&
                                  !searching &&
                                  copied.canPasteInto(_directory) &&
                                  !_loading &&
                                  !_copyBusy
                              ? _pasteTextFile
                              : null,
                          icon: const Icon(Icons.content_paste, size: 18),
                          label: const MobileText('Paste here'),
                        ),
                      ),
                    ],
                  ),
                ),
              )
            : canCreate && !embedded
            ? SafeArea(
                top: false,
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(12, 8, 12, 12),
                  child: FilledButton.icon(
                    onPressed: _loading || _copyBusy ? null : _createTextFile,
                    icon: const Icon(Icons.note_add_outlined),
                    label: const MobileText('New text file'),
                  ),
                ),
              )
            : null,
      ),
    );
  }
}
