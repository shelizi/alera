import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_workspace_search_history_repository.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_diff_screen.dart';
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
  recovery,
}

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
  final List<MobileWorkspaceDirectoryEntry> _items = [];
  String _directory = '';
  int _nextOffset = 0;
  int _generation = 0;
  bool _showHidden = false;
  bool _hasMore = false;
  bool _loading = false;
  bool _showingActions = false;
  String? _error;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _load(reset: true);
    });
  }

  String get _parent {
    if (_directory.isEmpty) return '';
    final index = _directory.lastIndexOf('/');
    return index < 0 ? '' : _directory.substring(0, index);
  }

  void _navigate(String directory) {
    if (directory == _directory) return;
    _directory = directory;
    _load(reset: true);
  }

  Future<void> _openFile(
    String relativePath, {
    MobileWorkspaceContentHit? contentHit,
    WorkspaceFileShortcut? shortcut,
  }) async {
    await Navigator.of(context).push<void>(
      MaterialPageRoute<void>(
        builder: (_) => WorkspaceFileViewerScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          relativePath: relativePath,
          contentHit: contentHit,
          initialShortcut: shortcut,
        ),
      ),
    );
    if (mounted) await _load(reset: true);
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
                ? (file) => client.saveWorkspaceText(
                    workspaceId: widget.workspaceId,
                    relativePath: file.relativePath,
                    expectedSha256: file.expectedSha256,
                    text: file.newText,
                  )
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
                ),
            quickOpen: _quickOpen,
          ),
        ),
      );
      if (mounted) await _load(reset: true);
    } on Object catch (error, trace) {
      _logger.warning('Content search unavailable', error, trace);
      if (mounted) setState(() => _error = 'Workspace search unavailable.');
    }
  }

  Future<void> _entryActions(MobileWorkspaceDirectoryEntry entry) async {
    if (_showingActions || _loading || !_items.contains(entry)) return;
    final client = ref
        .read(hostConnectionControllerProvider(widget.hostId))
        .value;
    final generation = _generation;
    if (client == null) return;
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
          !_items.contains(entry)) {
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
    await _load(reset: true);
    if (!mounted) return;
    await _openFile(path);
  }

  Future<void> _load({required bool reset}) async {
    if (_loading && !reset) return;
    final generation = reset ? ++_generation : _generation;
    final directory = _directory;
    final offset = reset ? 0 : _nextOffset;
    setState(() {
      _loading = true;
      _error = null;
      if (reset) {
        _items.clear();
        _nextOffset = 0;
        _hasMore = false;
      }
    });
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      final result = await client.listWorkspaceDirectory(
        workspaceId: widget.workspaceId,
        relativePath: directory,
        offset: offset,
        limit: 100,
        showHidden: _showHidden,
      );
      if (!mounted || generation != _generation) return;
      setState(() {
        _items.addAll(result.items);
        _nextOffset = result.nextOffset;
        _hasMore = result.hasMore;
      });
    } on Object catch (error, trace) {
      _logger.warning('Workspace directory listing failed', error, trace);
      if (mounted && generation == _generation) {
        setState(() => _error = error.toString());
      }
    } finally {
      if (mounted && generation == _generation) {
        setState(() => _loading = false);
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final canSearchContent =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceContentSearch ==
        true;
    final canCreate =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceTextCreate ==
        true;
    final canTrash =
        ref
            .watch(hostConnectionControllerProvider(widget.hostId))
            .value
            ?.supportsWorkspaceTextTrash ==
        true;
    final components = _directory.isEmpty ? <String>[] : _directory.split('/');
    return PopScope(
      canPop: _directory.isEmpty,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop && _directory.isNotEmpty) _navigate(_parent);
      },
      child: Scaffold(
        appBar: AppBar(
          title: Text(widget.workspaceName, overflow: TextOverflow.ellipsis),
          leading: _directory.isNotEmpty
              ? IconButton(
                  tooltip: 'Parent folder',
                  onPressed: () => _navigate(_parent),
                  icon: const Icon(Icons.arrow_back),
                )
              : null,
          actions: [
            PopupMenuButton<String>(
              tooltip: 'File browser options',
              onSelected: (action) async {
                switch (action) {
                  case 'recovery':
                    await Navigator.of(context).push<void>(
                      MaterialPageRoute<void>(
                        builder: (_) => WorkspaceTrashScreen(
                          hostId: widget.hostId,
                          workspaceId: widget.workspaceId,
                        ),
                      ),
                    );
                    if (mounted) await _load(reset: true);
                  case 'hidden':
                    _showHidden = !_showHidden;
                    await _load(reset: true);
                  case 'refresh':
                    await _load(reset: true);
                }
              },
              itemBuilder: (_) => [
                if (canTrash)
                  const PopupMenuItem(
                    value: 'recovery',
                    child: Text('Recoverable files'),
                  ),
                PopupMenuItem(
                  value: 'hidden',
                  child: Text(
                    _showHidden ? 'Hide hidden files' : 'Show hidden files',
                  ),
                ),
                const PopupMenuItem(
                  value: 'refresh',
                  child: Text('Refresh Folder'),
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
                    OutlinedButton.icon(
                      key: const ValueKey('directory-quick-open'),
                      onPressed: _quickOpen,
                      icon: const Icon(
                        Icons.insert_drive_file_outlined,
                        size: 18,
                      ),
                      label: const Text('Find file'),
                    ),
                    if (canSearchContent)
                      OutlinedButton.icon(
                        key: const ValueKey('directory-content-search'),
                        onPressed: _contentSearch,
                        icon: const Icon(Icons.search, size: 18),
                        label: const Text('Find text'),
                      ),
                  ],
                ),
              ),
              SingleChildScrollView(
                key: ValueKey('breadcrumb-$_directory'),
                scrollDirection: Axis.horizontal,
                reverse: true,
                padding: const EdgeInsets.symmetric(horizontal: 8),
                child: Row(
                  children: [
                    TextButton.icon(
                      onPressed: _directory.isEmpty
                          ? null
                          : () => _navigate(''),
                      icon: const Icon(Icons.folder_outlined, size: 18),
                      label: const Text('Files'),
                    ),
                    for (var index = 0; index < components.length; index++) ...[
                      const Icon(Icons.chevron_right, size: 16),
                      Tooltip(
                        message: components.take(index + 1).join('/'),
                        child: TextButton(
                          key: ValueKey(
                            'folder-crumb-${components.take(index + 1).join('/')}',
                          ),
                          onPressed: index == components.length - 1
                              ? null
                              : () => _navigate(
                                  components.take(index + 1).join('/'),
                                ),
                          child: ConstrainedBox(
                            constraints: const BoxConstraints(maxWidth: 180),
                            child: Text(
                              components[index],
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                            ),
                          ),
                        ),
                      ),
                    ],
                  ],
                ),
              ),
              const Divider(height: 1),
              Expanded(
                child: RefreshIndicator(
                  onRefresh: () => _load(reset: true),
                  child: ListView(
                    key: PageStorageKey('directory:$_directory'),
                    physics: const AlwaysScrollableScrollPhysics(),
                    children: <Widget>[
                      if (_directory.isNotEmpty)
                        ListTile(
                          leading: const Icon(
                            Icons.drive_folder_upload_outlined,
                          ),
                          title: const Text('..'),
                          onTap: () => _navigate(_parent),
                        ),
                      for (final entry in _items)
                        ListTile(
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
                            onPressed: _loading
                                ? null
                                : () => _entryActions(entry),
                          ),
                          onLongPress: _loading
                              ? null
                              : () => _entryActions(entry),
                          onTap: () {
                            if (entry.isDirectory) {
                              _navigate(entry.relativePath);
                            } else {
                              _openFile(entry.relativePath);
                            }
                          },
                        ),
                      if (_loading)
                        const Padding(
                          padding: AleraTokens.contentPadding,
                          child: Center(child: CircularProgressIndicator()),
                        ),
                      if (_error != null)
                        ListTile(
                          leading: const Icon(Icons.error_outline),
                          title: Text(_error!),
                          trailing: const Icon(Icons.refresh),
                          onTap: () => _load(reset: _items.isEmpty),
                        ),
                      if (!_loading && _hasMore)
                        ListTile(
                          title: const Text('Load more files'),
                          leading: const Icon(Icons.expand_more),
                          onTap: () => _load(reset: false),
                        ),
                      if (!_loading && _error == null && _items.isEmpty)
                        const ListTile(title: Text('This folder is empty')),
                    ],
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
