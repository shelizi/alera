import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_browse_cache.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_directory_breadcrumb.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_create_folder_dialog.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// Choose only a directory supplied by the authenticated workspace browser.
/// This deliberately offers no arbitrary filesystem path input or folder
/// creation. The host independently validates the selected directory.
class WorkspaceDirectoryPickerScreen extends ConsumerStatefulWidget {
  const WorkspaceDirectoryPickerScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.sourceDirectory,
    required this.fileName,
    this.allowSourceDirectory = false,
    this.allowCreateFolder = true,
  });

  final String hostId;
  final String workspaceId;
  final String sourceDirectory;
  final String fileName;
  final bool allowSourceDirectory;
  final bool allowCreateFolder;

  @override
  ConsumerState<WorkspaceDirectoryPickerScreen> createState() =>
      _WorkspaceDirectoryPickerScreenState();
}

class _WorkspaceDirectoryPickerScreenState
    extends ConsumerState<WorkspaceDirectoryPickerScreen> {
  static final Logger _logger = Logger('WorkspaceDirectoryPicker');
  late final MobileWorkspaceBrowseCache _cache;
  final _scroll = ScrollController(keepScrollOffset: false);
  List<MobileWorkspaceDirectoryEntry> _folders = [];
  Set<String> _seenPaths = {};
  MobileRuntimeClient? _source;
  String _directory = '';
  int _generation = 0;
  int _nextOffset = 0;
  bool _more = false;
  bool _loading = true;
  bool _verified = false;
  bool _creatingFolder = false;
  bool _pageScheduled = false;
  String? _error;

  MobileRuntimeClient? _currentSource() {
    final state = ref.read(hostConnectionControllerProvider(widget.hostId));
    return state is AsyncData && !state.isLoading ? state.value : null;
  }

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

  String get _parent {
    final index = _directory.lastIndexOf('/');
    return index < 0 ? '' : _directory.substring(0, index);
  }

  void _navigate(String path) {
    if (path == _directory) return;
    _directory = path;
    unawaited(_load(reset: true));
  }

  void _onScroll() {
    if (_pageScheduled ||
        _loading ||
        !_verified ||
        !_more ||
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
          !_verified ||
          !_more ||
          _error != null ||
          !_scroll.hasClients ||
          _scroll.position.extentAfter > AleraTokens.minTapTarget * 6 ||
          ModalRoute.of(context)?.isCurrent != true ||
          !identical(_source, _currentSource())) {
        return;
      }
      unawaited(_load(reset: false));
    });
  }

  Future<void> _load({required bool reset}) async {
    if (!reset && (_loading || !_verified || !_more)) return;
    final generation = ++_generation;
    final directory = _directory;
    final current = _currentSource();
    final cached = reset
        ? _cache.directory((
            widget.hostId,
            widget.workspaceId,
            directory,
            false,
          ), current)
        : null;
    final offset = reset ? 0 : _nextOffset;
    bool currentRequest() => mounted && generation == _generation;
    setState(() {
      _loading = true;
      _error = null;
      if (reset) {
        _source = current;
        _verified = false;
        _folders =
            cached?.entries.where((entry) => entry.isDirectory).toList() ?? [];
        _seenPaths = {};
        _nextOffset = 0;
        _more = false;
      }
    });
    if (reset) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (currentRequest() && _scroll.hasClients) _scroll.jumpTo(0);
      });
    }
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
      final page = await client.listWorkspaceDirectory(
        workspaceId: widget.workspaceId,
        relativePath: directory,
        offset: offset,
        limit: 100,
      );
      if (!currentRequest() || !identical(client, _currentSource())) return;
      final seen = reset ? <String>{} : {..._seenPaths};
      if (page.items.length > 100 ||
          page.nextOffset < offset ||
          (page.hasMore && (page.items.isEmpty || page.nextOffset <= offset)) ||
          page.items.any(
            (entry) =>
                !_directChild(directory, entry) ||
                !seen.add(entry.relativePath),
          )) {
        throw const FormatException(
          'Folder listing changed. Refresh to retry.',
        );
      }
      setState(() {
        _source = client;
        _verified = true;
        _folders = [
          if (!reset) ..._folders,
          ...page.items.where((entry) => entry.isDirectory),
        ];
        _seenPaths = seen;
        _nextOffset = page.nextOffset;
        _more = page.hasMore;
      });
    } on Object catch (error, trace) {
      _logger.warning('Destination folder listing failed', error, trace);
      if (currentRequest()) {
        setState(() {
          if (reset || error is FormatException) {
            _verified = false;
            _folders = [];
          }
          _error = error is FormatException ? error.message : error.toString();
        });
      }
    } finally {
      if (currentRequest()) setState(() => _loading = false);
    }
  }

  bool _directChild(String directory, MobileWorkspaceDirectoryEntry entry) {
    final name = entry.name;
    return name.isNotEmpty &&
        name != '.' &&
        name != '..' &&
        !name.contains('/') &&
        !name.contains('\\') &&
        entry.relativePath == (directory.isEmpty ? name : '$directory/$name');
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
      if (created != null &&
          identical(client, _currentSource()) &&
          _directory == directory &&
          generation == _generation) {
        _navigate(created);
      } else if (attempted && _directory == directory) {
        await _load(reset: true);
      }
    } finally {
      if (mounted) setState(() => _creatingFolder = false);
    }
  }

  void _select() {
    final source = _currentSource();
    if (!_verified ||
        _loading ||
        _error != null ||
        source == null ||
        !identical(source, _source) ||
        (!widget.allowSourceDirectory &&
            _directory == widget.sourceDirectory)) {
      return;
    }
    Navigator.of(context).pop(_directory);
  }

  @override
  Widget build(BuildContext context) {
    final provider = hostConnectionControllerProvider(widget.hostId);
    final connection = ref.watch(provider);
    final client = connection is AsyncData && !connection.isLoading
        ? connection.value
        : null;
    ref.listen(provider, (previous, next) {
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
    final folders = sameSource ? _folders : <MobileWorkspaceDirectoryEntry>[];
    final destination = _directory.isEmpty
        ? '/${widget.fileName}'
        : '/$_directory/${widget.fileName}';
    final canCreateFolder =
        widget.allowCreateFolder &&
        verified &&
        client.supportsWorkspaceDirectoryCreate;
    final canSelect =
        verified &&
        !_creatingFolder &&
        !_loading &&
        _error == null &&
        (widget.allowSourceDirectory || _directory != widget.sourceDirectory);
    return PopScope(
      canPop: _directory.isEmpty,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop && _directory.isNotEmpty) _navigate(_parent);
      },
      child: Scaffold(
        appBar: AppBar(
          title: const MobileText('Choose destination folder'),
          leading: _directory.isNotEmpty
              ? IconButton(
                  tooltip: mobileText(context, 'Parent folder'),
                  onPressed: () => _navigate(_parent),
                  icon: const Icon(Icons.arrow_upward),
                )
              : null,
          actions: [
            if (canCreateFolder)
              IconButton(
                tooltip: mobileText(context, 'New folder'),
                icon: const Icon(Icons.create_new_folder_outlined),
                onPressed: _loading || _creatingFolder ? null : _createFolder,
              ),
            IconButton(
              tooltip: mobileText(context, 'Refresh Folder'),
              onPressed: () => _load(reset: true),
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        body: SafeArea(
          child: Column(
            children: [
              MobileDirectoryBreadcrumb(
                directory: _directory,
                onNavigate: _navigate,
              ),
              const Divider(height: 1),
              if (_loading && folders.isNotEmpty && !verified)
                const LinearProgressIndicator(minHeight: AleraTokens.strokeSm),
              if (_loading && folders.isNotEmpty && !verified)
                Padding(
                  padding: AleraTokens.contentPadding,
                  child: MobileText(
                    'Checking folder… · Cached read-only list',
                    key: const ValueKey('mobile-destination-cache-verifying'),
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
                        (_directory.isEmpty ? 0 : 1) + folders.length + 1,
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
                      final row = index - (_directory.isEmpty ? 0 : 1);
                      if (row < folders.length) {
                        final folder = folders[row];
                        return ListTile(
                          key: ValueKey<String>(folder.relativePath),
                          leading: const Icon(Icons.folder_outlined),
                          title: Text(
                            folder.name,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                          trailing: const Icon(Icons.chevron_right),
                          onTap: verified && !_loading
                              ? () => _navigate(folder.relativePath)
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
                          title: Text(
                            mobileText(
                              context,
                              _error ?? connection.error.toString(),
                            ),
                          ),
                          trailing: const Icon(Icons.refresh),
                          onTap: () => _load(reset: !verified || !_more),
                        );
                      }
                      if (verified && _more) {
                        return ListTile(
                          leading: const Icon(Icons.expand_more),
                          title: const MobileText('Load more folders'),
                          onTap: () => _load(reset: false),
                        );
                      }
                      if (verified && folders.isEmpty) {
                        return const ListTile(
                          title: MobileText('No subfolders'),
                        );
                      }
                      return const SizedBox.shrink();
                    },
                  ),
                ),
              ),
              const Divider(height: 1),
              Padding(
                padding: AleraTokens.contentPadding,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Tooltip(
                      message: destination,
                      child: Text(
                        mobileText(context, 'Destination: {path}', {
                          'path': destination,
                        }),
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    const SizedBox(height: AleraTokens.space8),
                    FilledButton.icon(
                      onPressed: canSelect ? _select : null,
                      icon: const Icon(Icons.drive_file_move_outline),
                      label: const MobileText('Select this folder'),
                    ),
                    MobileText(
                      !widget.allowSourceDirectory &&
                              _directory == widget.sourceDirectory
                          ? 'This is the current folder. Choose a different destination.'
                          : 'The host never overwrites an existing file.',
                      style: Theme.of(context).textTheme.bodySmall,
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
