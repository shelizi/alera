import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_browse_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_workspace_search_history_repository.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_diff_screen.dart';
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

enum _ExplorerAction {
  open,
  copyPath,
  createHere,
  edit,
  diff,
  rename,
  move,
  duplicate,
  recovery,
}

enum _DirectoryAction { createFolder, hidden, refresh, recovery }

/// Runtime-backed directory navigation. The server scans a single directory,
/// pages at 100 entries and never follows symlinks into another worktree.
class WorkspaceDirectoryBrowserScreen extends ConsumerStatefulWidget {
  const WorkspaceDirectoryBrowserScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.workspaceName,
  });

  final String hostId;
  final String workspaceId;
  final String workspaceName;

  @override
  ConsumerState<WorkspaceDirectoryBrowserScreen> createState() =>
      _WorkspaceDirectoryBrowserScreenState();
}

class _WorkspaceDirectoryBrowserScreenState
    extends ConsumerState<WorkspaceDirectoryBrowserScreen> {
  static final Logger _logger = Logger('MobileDirectoryBrowser');
  List<MobileWorkspaceDirectoryEntry> _items = [];
  late final MobileWorkspaceBrowseCache _cache;
  final _scroll = ScrollController(keepScrollOffset: false);
  MobileRuntimeClient? _source;
  bool _verified = false;
  bool _creatingFolder = false;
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

  @override
  void initState() {
    super.initState();
    _cache = ref.read(mobileWorkspaceBrowseCacheProvider);
    _scroll.addListener(_onScroll);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) unawaited(_load(reset: true));
    });
  }

  @override
  void dispose() {
    _generation++;
    _scroll.removeListener(_onScroll);
    _scroll.dispose();
    super.dispose();
  }

  void _saveScroll() {
    if (_verified && !_restoring && _scroll.hasClients) {
      _cache.saveOffset(_scope, _source, _scroll.offset);
    }
  }

  void _onScroll() {
    _saveScroll();
    if (_pageScheduled ||
        _loading ||
        _restoring ||
        !_verified ||
        !_hasMore ||
        _error != null ||
        !_scroll.hasClients ||
        _scroll.position.extentAfter > AleraTokens.minTapTarget * 6) {
      return;
    }
    _pageScheduled = true;
    final generation = _generation;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _pageScheduled = false;
      if (!mounted ||
          generation != _generation ||
          _loading ||
          _restoring ||
          !_verified ||
          !_hasMore ||
          _error != null ||
          !_scroll.hasClients ||
          _scroll.position.extentAfter > AleraTokens.minTapTarget * 6 ||
          ModalRoute.of(context)?.isCurrent != true ||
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

  void _invalidateWorkspace() =>
      _cache.invalidateWorkspace(widget.hostId, widget.workspaceId);

  String get _parent {
    if (_directory.isEmpty) return '';
    final index = _directory.lastIndexOf('/');
    return index < 0 ? '' : _directory.substring(0, index);
  }

  void _navigate(String directory) {
    if (directory == _directory) return;
    _saveScroll();
    _directory = directory;
    unawaited(_load(reset: true));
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
    if (_showingActions || _loading || !_verified || !_items.contains(entry))
      return;
    final client = ref
        .read(hostConnectionControllerProvider(widget.hostId))
        .value;
    final generation = _generation;
    if (client == null ||
        !identical(client, _source) ||
        !identical(client, _currentSource()))
      return;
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
                  if (textCandidate && client.supportsWorkspaceTextEdit)
                    item(
                      _ExplorerAction.edit,
                      Icons.edit_outlined,
                      'Edit text',
                    ),
                  if (textCandidate && client.supportsWorkspaceTextCreate)
                    item(
                      _ExplorerAction.duplicate,
                      Icons.copy_all_outlined,
                      'Duplicate text file',
                    ),
                  if (textCandidate && client.supportsWorkspaceTextRename)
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
            await _openFile(entry.relativePath);
          }
        case _ExplorerAction.copyPath:
          await Clipboard.setData(ClipboardData(text: entry.relativePath));
          if (mounted) {
            ScaffoldMessenger.of(context).showSnackBar(
              const SnackBar(content: Text('Relative path copied')),
            );
          }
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
        case _ExplorerAction.edit:
          await _openFile(
            entry.relativePath,
            shortcut: WorkspaceFileShortcut.edit,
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
      }
    } on Object catch (error, trace) {
      _logger.warning('Explorer shortcut unavailable', error, trace);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: Text('File action unavailable. Refresh and try again.'),
          ),
        );
      }
    } finally {
      _showingActions = false;
    }
  }

  Future<void> _createTextFile({String? directory}) async {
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

  Future<void> _load({required bool reset}) async {
    if (!reset && (_loading || !_verified || !_hasMore)) return;
    final generation = ++_generation;
    final scope = _scope;
    final current = _currentSource();
    final previous = reset ? _cache.directory(scope, current) : null;
    final restoreOffset = previous?.offset ?? 0.0;
    final desiredCount = previous?.entries.length ?? 0;
    final items = reset ? <MobileWorkspaceDirectoryEntry>[] : [..._items];
    final paths = {for (final entry in items) entry.relativePath};
    var offset = reset ? 0 : _nextOffset;
    bool currentRequest() => mounted && generation == _generation;
    setState(() {
      _loading = true;
      _error = null;
      _requiresFullRefresh = false;
      if (reset) {
        _verified = false;
        _source = current;
        _items = previous == null ? [] : [...previous.entries];
        _nextOffset = 0;
        _hasMore = false;
      }
    });
    if (reset) _restoreScroll(generation, restoreOffset);
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!currentRequest()) return;
      if (!reset && !identical(client, _source)) {
        unawaited(_load(reset: true));
        return;
      }
      _source = client;
      bool more;
      do {
        final result = await client.listWorkspaceDirectory(
          workspaceId: scope.$2,
          relativePath: scope.$3,
          offset: offset,
          limit: 100,
          showHidden: scope.$4,
        );
        if (!currentRequest() || !identical(client, _currentSource())) return;
        if (result.items.length > 100 ||
            result.nextOffset < offset ||
            (result.hasMore &&
                (result.nextOffset <= offset || result.items.isEmpty)) ||
            result.items.any(
              (entry) =>
                  entry.relativePath.isEmpty || !paths.add(entry.relativePath),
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
      _cache.recordDirectory(scope, client, items, savedOffset);
      setState(() {
        _source = client;
        _items = items;
        _verified = true;
        _nextOffset = offset;
        _hasMore = more;
      });
      if (reset) _restoreScroll(generation, savedOffset);
    } on Object catch (error, trace) {
      _logger.warning('Workspace directory listing failed', error, trace);
      if (currentRequest()) {
        setState(() {
          if (reset) {
            _items = [];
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
        ScaffoldMessenger.of(context)
            .showSnackBar(SnackBar(content: Text('Folder created: $created')));
      }
    } finally {
      if (mounted) setState(() => _creatingFolder = false);
    }
  }

  Future<void> _directoryAction(_DirectoryAction action) async {
    switch (action) {
      case _DirectoryAction.createFolder:
        await _createFolder();
      case _DirectoryAction.hidden:
        _saveScroll();
        _showHidden = !_showHidden;
        await _load(reset: true);
      case _DirectoryAction.refresh:
        await _load(reset: true);
      case _DirectoryAction.recovery:
        final client = _currentSource();
        if (!_verified ||
            client == null ||
            !identical(client, _source) ||
            !client.supportsWorkspaceTextTrash) {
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

  @override
  Widget build(BuildContext context) {
    final connectionProvider = hostConnectionControllerProvider(widget.hostId);
    final connection = ref.watch(connectionProvider);
    final client = connection is AsyncData && !connection.isLoading
        ? connection.value
        : null;
    ref.listen(connectionProvider, (previous, next) {
      final nextClient = next is AsyncData && !next.isLoading
          ? next.value
          : null;
      if (nextClient == null) {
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
    final verified = sameSource && _verified;
    final items = sameSource ? _items : <MobileWorkspaceDirectoryEntry>[];
    final canSearchContent = client?.supportsWorkspaceContentSearch == true;
    final canCreate = verified && client.supportsWorkspaceTextCreate;
    final canCreateFolder = verified && client.supportsWorkspaceDirectoryCreate;
    final canTrash = verified && client.supportsWorkspaceTextTrash;
    return PopScope(
      canPop: _directory.isEmpty,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop && _directory.isNotEmpty) _navigate(_parent);
      },
      child: Scaffold(
        appBar: AppBar(
          title: Text(
            _directory.isEmpty
                ? widget.workspaceName
                : _directory.split('/').last,
            overflow: TextOverflow.ellipsis,
          ),
          leading: _directory.isNotEmpty
              ? IconButton(
                  tooltip: 'Parent folder',
                  onPressed: () => _navigate(_parent),
                  icon: const Icon(Icons.arrow_upward),
                )
              : null,
          actions: <Widget>[
            PopupMenuButton<_DirectoryAction>(
              tooltip: 'Folder actions',
              onSelected: _directoryAction,
              itemBuilder: (_) => [
                if (canCreateFolder)
                  PopupMenuItem(
                    value: _DirectoryAction.createFolder,
                    enabled: !_loading && !_creatingFolder,
                    child: const ListTile(
                      dense: true,
                      leading: Icon(Icons.create_new_folder_outlined),
                      title: Text('New folder'),
                    ),
                  ),
                PopupMenuItem(
                  value: _DirectoryAction.hidden,
                  child: ListTile(
                    dense: true,
                    leading: Icon(
                      _showHidden ? Icons.visibility : Icons.visibility_off,
                    ),
                    title: Text(
                      _showHidden ? 'Hide hidden files' : 'Show hidden files',
                    ),
                  ),
                ),
                const PopupMenuItem(
                  value: _DirectoryAction.refresh,
                  child: ListTile(
                    dense: true,
                    leading: Icon(Icons.refresh),
                    title: Text('Refresh Folder'),
                  ),
                ),
                if (canTrash)
                  const PopupMenuItem(
                    value: _DirectoryAction.recovery,
                    child: ListTile(
                      dense: true,
                      leading: Icon(Icons.restore_from_trash_outlined),
                      title: Text('Recoverable files'),
                    ),
                  ),
              ],
            ),
          ],
        ),
        body: SafeArea(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(12, 4, 12, 4),
                child: Wrap(
                  spacing: 8,
                  runSpacing: 4,
                  children: [
                    Tooltip(
                      message: 'Quick Open File',
                      child: OutlinedButton.icon(
                        key: const ValueKey('directory-quick-open'),
                        onPressed: client == null ? null : _quickOpen,
                        icon: const Icon(
                          Icons.insert_drive_file_outlined,
                          size: 18,
                        ),
                        label: const Text('Find file'),
                      ),
                    ),
                    if (canSearchContent)
                      OutlinedButton.icon(
                        key: const ValueKey('directory-content-search'),
                        onPressed: client == null ? null : _contentSearch,
                        icon: const Icon(Icons.search, size: 18),
                        label: const Text('Find text'),
                      ),
                  ],
                ),
              ),
              MobileDirectoryBreadcrumb(
                directory: _directory,
                onNavigate: _navigate,
              ),
              const Divider(height: 1),
              if (_loading && items.isNotEmpty && !verified)
                const LinearProgressIndicator(minHeight: AleraTokens.strokeSm),
              if (_loading && items.isNotEmpty && !verified)
                Padding(
                  padding: AleraTokens.contentPadding,
                  child: Text(
                    'Checking folder… · Cached read-only list',
                    key: const ValueKey('mobile-folder-cache-verifying'),
                    style: Theme.of(context).textTheme.labelSmall,
                  ),
                ),
              Expanded(
                child: RefreshIndicator(
                  onRefresh: () => _load(reset: true),
                  child: ListView.builder(
                    controller: _scroll,
                    physics: const AlwaysScrollableScrollPhysics(),
                    itemCount:
                        (_directory.isNotEmpty ? 1 : 0) + items.length + 1,
                    itemBuilder: (context, index) {
                      if (_directory.isNotEmpty && index == 0) {
                        return ListTile(
                          leading: const Icon(
                            Icons.drive_folder_upload_outlined,
                          ),
                          title: const Text('..'),
                          onTap: () => _navigate(_parent),
                        );
                      }
                      final row = index - (_directory.isNotEmpty ? 1 : 0);
                      if (row < items.length) {
                        final entry = items[row];
                        return ListTile(
                          key: ValueKey<String>(entry.relativePath),
                          leading: Icon(
                            entry.isDirectory
                                ? Icons.folder_outlined
                                : workspaceFileIcon(entry.relativePath),
                          ),
                          title: Text(
                            entry.name,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                          subtitle: entry.isDirectory
                              ? null
                              : Text('${entry.sizeBytes} bytes'),
                          trailing: IconButton(
                            tooltip: 'Actions for ${entry.name}',
                            icon: const Icon(Icons.more_vert),
                            onPressed: verified && !_loading
                                ? () => _entryActions(entry)
                                : null,
                          ),
                          onLongPress: verified && !_loading
                              ? () => _entryActions(entry)
                              : null,
                          onTap: verified
                              ? () {
                                  if (entry.isDirectory) {
                                    _navigate(entry.relativePath);
                                  } else {
                                    unawaited(_openFile(entry.relativePath));
                                  }
                                }
                              : null,
                        );
                      }
                      if (_loading ||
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
                      if (verified && _hasMore) {
                        return ListTile(
                          title: const Text('Load more files'),
                          leading: const Icon(Icons.expand_more),
                          onTap: () => _load(reset: false),
                        );
                      }
                      if (verified && items.isEmpty) {
                        return const ListTile(
                          title: Text('This folder is empty'),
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
        bottomNavigationBar: canCreate
            ? SafeArea(
                top: false,
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(12, 8, 12, 12),
                  child: FilledButton.icon(
                    onPressed: _loading ? null : _createTextFile,
                    icon: const Icon(Icons.note_add_outlined),
                    label: const Text('New text file'),
                  ),
                ),
              )
            : null,
      ),
    );
  }
}
