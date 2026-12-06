import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_browse_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_workspace_search_history_repository.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_content_search_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_create_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_trash_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

enum _DirectoryAction { hidden, refresh, recovery }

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
  }) async {
    var changed = false;
    await Navigator.of(context).push<void>(
      MaterialPageRoute<void>(
        builder: (_) => WorkspaceFileViewerScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          relativePath: relativePath,
          contentHit: contentHit,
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

  Future<void> _createTextFile() async {
    final path = await Navigator.of(context).push<String>(
      MaterialPageRoute<String>(
        builder: (_) => WorkspaceTextCreateScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          directory: _directory,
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

  Future<void> _directoryAction(_DirectoryAction action) async {
    switch (action) {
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
            if (canCreate)
              IconButton(
                tooltip: 'New text file',
                icon: const Icon(Icons.note_add_outlined),
                onPressed: _createTextFile,
              ),
            IconButton(
              tooltip: 'Quick Open File',
              icon: const Icon(Icons.insert_drive_file_outlined),
              onPressed: client == null ? null : _quickOpen,
            ),
            if (canSearchContent)
              IconButton(
                tooltip: 'Search in workspace',
                icon: const Icon(Icons.search),
                onPressed: _contentSearch,
              ),
            PopupMenuButton<_DirectoryAction>(
              tooltip: 'Folder actions',
              onSelected: _directoryAction,
              itemBuilder: (_) => [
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
            children: [
              _DirectoryBreadcrumb(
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
                                : Icons.insert_drive_file_outlined,
                          ),
                          title: Text(
                            entry.name,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                          subtitle: entry.isDirectory
                              ? null
                              : Text('${entry.sizeBytes} bytes'),
                          trailing: const Icon(Icons.chevron_right),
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
      ),
    );
  }
}

/// A fixed, horizontally scrollable path gives the phone a direct route to
/// every ancestor without consuming the list's scroll position.
class _DirectoryBreadcrumb extends StatelessWidget {
  const _DirectoryBreadcrumb({
    required this.directory,
    required this.onNavigate,
  });

  final String directory;
  final ValueChanged<String> onNavigate;

  @override
  Widget build(BuildContext context) {
    final parts = directory.isEmpty ? <String>[] : directory.split('/');
    final paths = <String>[''];
    for (final part in parts) {
      paths.add(paths.last.isEmpty ? part : '${paths.last}/$part');
    }
    return Align(
      alignment: Alignment.centerLeft,
      child: SingleChildScrollView(
        key: ValueKey(directory),
        scrollDirection: Axis.horizontal,
        reverse: true,
        padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            for (var i = 0; i < paths.length; i++) ...[
              if (i > 0)
                const Icon(Icons.chevron_right, size: AleraTokens.space16),
              if (i == paths.length - 1)
                Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: AleraTokens.space12,
                    vertical: AleraTokens.space8,
                  ),
                  child: Tooltip(
                    message: paths[i].isEmpty ? '/' : '/${paths[i]}',
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(
                        maxWidth: AleraTokens.tabTitleMaxWidthEditor,
                      ),
                      child: Text(
                        i == 0 ? 'Root' : parts[i - 1],
                        overflow: TextOverflow.ellipsis,
                        style: Theme.of(context).textTheme.labelLarge,
                      ),
                    ),
                  ),
                )
              else
                TextButton(
                  key: ValueKey('mobile-folder-ancestor-${paths[i]}'),
                  style: TextButton.styleFrom(
                    minimumSize: const Size(
                      AleraTokens.minTapTarget,
                      AleraTokens.minTapTarget,
                    ),
                    padding: const EdgeInsets.symmetric(
                      horizontal: AleraTokens.space8,
                    ),
                  ),
                  onPressed: () => onNavigate(paths[i]),
                  child: Tooltip(
                    message: paths[i].isEmpty ? '/' : '/${paths[i]}',
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(
                        maxWidth: AleraTokens.tabTitleMaxWidthEditor,
                      ),
                      child: Text(
                        i == 0 ? 'Root' : parts[i - 1],
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                  ),
                ),
            ],
          ],
        ),
      ),
    );
  }
}
