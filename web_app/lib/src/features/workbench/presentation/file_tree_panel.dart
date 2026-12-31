import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/version/application/page_work.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/page_state.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';
import 'package:alera_web/src/features/workbench/application/workbench_place_controller.dart';
import 'package:alera_web/src/features/workbench/application/workspace_file_actions.dart';
import 'package:alera_web/src/features/workbench/domain/moved_path.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/file_icon.dart';
import 'package:alera_web/src/features/workbench/presentation/file_menus.dart';
import 'package:alera_web/src/features/workbench/presentation/file_search_results.dart';
import 'package:alera_web/src/features/workbench/presentation/recently_deleted_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/path_drag.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// File tree with search by name, and menus to create, rename and
/// delete. A folder is read from the Host when it is expanded.
class const FileTreePanel({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final ValueChanged<WorkbenchDocument> onOpen,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<FileTreePanel> createState() => _FileTreePanelState();
}

class _FileTreePanelState extends ConsumerState<FileTreePanel>
    with AutomaticKeepAliveClientMixin {
  static const _typingPause = Duration(milliseconds: 150);

  late final _store = ref.read(pageStateStoreProvider);
  late final _storeKey = 'files/${widget.runtimeId}/${widget.workspaceId}';
  late final _expanded = _store.strings(_storeKey);
  final _search = TextEditingController();
  Timer? _typing;
  String _query = '';
  bool _busy = false;

  @override
  void dispose() {
    _typing?.cancel();
    _search.dispose();
    super.dispose();
  }

  void _searchLater(String text) {
    _typing?.cancel();
    _typing = Timer(_typingPause, () => setState(() => _query = text.trim()));
  }

  void _expand(void Function() change) {
    setState(change);
    _store.write(_storeKey, _expanded.isEmpty ? null : [..._expanded]);
  }

  void _clearSearch() {
    _typing?.cancel();
    _search.clear();
    setState(() => _query = '');
  }

  DocumentKey _key(String path) => (
    runtimeId: widget.runtimeId,
    workspaceId: widget.workspaceId,
    path: path,
  );

  void _refresh() => ref
    ..invalidate(workspaceDirectoryProvider)
    ..invalidate(workspaceFileIndexProvider);

  Future<void> _act(
    WorkspaceFileActions actions,
    MobileWorkspaceDirectoryEntry? entry,
    FileAction action,
  ) async {
    try {
      switch (action) {
        case .newFile || .newFolder:
          await _create(actions, entry?.relativePath ?? '', action);
        case .upload:
          await _upload(actions, entry?.relativePath ?? '');
        case .rename:
          await _rename(actions, entry!);
        case .move || .copy:
          await _moveOrCopy(actions, entry!, copy: action == .copy);
        case .history:
          widget.onOpen(.historyOf(entry!.relativePath));
        case .copyPath:
          await Clipboard.setData(.new(text: entry!.relativePath));
        case .delete:
          await _delete(actions, entry!);
        case .recentlyDeleted:
          await showDialog<void>(
            context: context,
            builder: (_) => RecentlyDeletedDialog(
              actions: actions,
              onRestored: () {
                if (mounted) _refresh();
              },
            ),
          );
      }
    } on Object catch (error) {
      if (mounted) showError(context, error);
    }
  }

  /// Runs one Host request. Even a failed one may have changed something.
  Future<T> _request<T>(Future<T> request) async {
    setState(() => _busy = true);
    try {
      return await ref.read(pageWorkProvider).during(request);
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        _refresh();
      }
    }
  }

  String? _invalidName(String name) => isSafeMobileWorkspaceFileName(name)
      ? null
      : 'This name cannot be used for a file or folder.';

  Future<void> _create(
    WorkspaceFileActions actions,
    String folder,
    FileAction action,
  ) async {
    final name = await askName(
      context,
      title: folder.isEmpty
          ? action.label
          : context.tr('{action} in {folder}', {
              'action': context.tr(action.label),
              'folder': folder,
            }),
      current: '',
      action: 'Create',
      invalid: _invalidName,
    );
    if (name == null || !mounted) return;
    if (action == .newFolder) {
      final path = await _request(actions.createFolder(folder, name));
      if (mounted) _expand(() => _expanded.addAll([folder, path]));
      return;
    }
    final file = await _request(actions.createFile(folder, name));
    if (!mounted) return;
    _expand(() => _expanded.add(folder));
    // Opened first: a file being edited would not replace the previous one.
    widget.onOpen(.new(path: file.relativePath));
    ref
        .read(documentDraftsProvider.notifier)
        .put(_key(file.relativePath), .empty(file.sha256));
  }

  Future<void> _rename(
    WorkspaceFileActions actions,
    MobileWorkspaceDirectoryEntry entry,
  ) async {
    final name = await askName(
      context,
      title: entry.isDirectory ? 'Rename Folder' : 'Rename File',
      current: entry.name,
      invalid: _invalidName,
    );
    if (name == null || !mounted) return;
    await _relocate(entry, actions.rename(entry, name));
  }

  Future<void> _upload(WorkspaceFileActions actions, String folder) async {
    final files = await ref.read(terminalTransferProvider).choose();
    if (files.isEmpty || !mounted) return;
    await _request(actions.upload(folder, files, isCurrent: () => mounted));
    if (mounted && folder.isNotEmpty) _expand(() => _expanded.add(folder));
  }

  Future<void> _moveOrCopy(
    WorkspaceFileActions actions,
    MobileWorkspaceDirectoryEntry entry, {
    required bool copy,
  }) async {
    final to = await askName(
      context,
      title: context.tr(copy ? 'Copy {name}' : 'Move {name}', {
        'name': entry.name,
      }),
      current: entry.relativePath,
      action: copy ? 'Copy' : 'Move',
      label: 'New path in this workspace',
      invalid: (path) => isSafeWorkspacePath(path)
          ? null
          : 'Use a path such as folder/name.txt.',
    );
    if (to == null || !mounted) return;
    if (!copy) return _relocate(entry, actions.move(entry, to));
    await _request(actions.copy(entry, to));
    if (mounted) _expand(() => _expanded.add(splitPath(to).$1));
  }

  /// Keeps open files and folders open under the path [request] returns.
  Future<void> _relocate(
    MobileWorkspaceDirectoryEntry entry,
    Future<String> request,
  ) async {
    final follow = _follower(entry.relativePath);
    final path = await _request(request);
    follow(path);
    if (!mounted) return;
    final expanded = {
      for (final folder in _expanded)
        movedPath(folder, entry.relativePath, path) ?? folder,
    };
    _expand(
      () => _expanded
        ..clear()
        ..addAll(expanded),
    );
  }

  Future<void> _delete(
    WorkspaceFileActions actions,
    MobileWorkspaceDirectoryEntry entry,
  ) async {
    final path = entry.relativePath;
    final review = await _request(actions.reviewDelete(entry));
    if (!mounted) return;
    final unsaved = ref
        .read(documentDraftsProvider)
        .entries
        .any(
          (draft) =>
              draft.value.modified &&
              draft.key.runtimeId == widget.runtimeId &&
              draft.key.workspaceId == widget.workspaceId &&
              isPathAtOrIn(draft.key.path, path),
        );
    final confirmed = await confirmAction(
      context,
      title: context.tr('Delete {entry}?', {'entry': entry.name}),
      message: [
        if (entry.isDirectory)
          context.tr('This folder holds {count} files and folders.', {
            'count': review.entryCount,
          }),
        context.tr(
          'You can restore it from Recently Deleted, but its dates and permissions may change.',
        ),
        if (unsaved) context.tr('Your unsaved edits will be lost.'),
      ].join('\n'),
      action: 'Delete',
    );
    if (!confirmed || !mounted) return;
    final follow = _follower(path);
    final messenger = ScaffoldMessenger.of(context);
    final (deleted, undo) = (
      context.tr('Deleted {path}', {'path': path}),
      context.tr('Undo'),
    );
    final item = await _request(actions.delete(review));
    follow(null);
    messenger.showSnackBar(
      SnackBar(
        content: Text(deleted),
        persist: false,
        action: SnackBarAction(
          label: undo,
          textColor: AleraTokens.foreground,
          onPressed: () => unawaited(_undo(actions, item, messenger)),
        ),
      ),
    );
  }

  Future<void> _undo(
    WorkspaceFileActions actions,
    MobileWorkspaceTrashEntry item,
    ScaffoldMessengerState messenger,
  ) async {
    try {
      await actions.restore(item);
    } on Object catch (error) {
      messenger.showSnackBar(SnackBar(content: Tr(errorText(error))));
    }
    if (mounted) _refresh();
  }

  /// Taken before a request, since the panel may be gone when it is done.
  void Function(String? to) _follower(String from) {
    final drafts = ref.read(documentDraftsProvider.notifier);
    final place = ref.read(workbenchPlaceControllerProvider.notifier);
    final key = _key(from);
    return (to) {
      drafts.follow(key, to);
      place.follow(key.workspaceId, from, to);
    };
  }

  // Switching to Changes and back must not collapse the tree.
  @override
  bool get wantKeepAlive => true;

  /// Flat rows, so that only the visible part of a large tree is built.
  Iterable<Widget> _rows(
    String folder,
    int depth,
    WorkspaceFileActions? actions,
  ) sync* {
    final entries = ref.watch(
      workspaceDirectoryProvider(widget.runtimeId, widget.workspaceId, folder),
    );
    final indent = AleraTokens.space12 * (depth + 1);
    if (entries.hasError && !entries.isLoading) {
      yield Padding(
        padding: EdgeInsets.only(left: indent, right: AleraTokens.space8),
        child: Tr(errorText(entries.error!)),
      );
    }
    if (!entries.hasValue && entries.isLoading) {
      yield const LinearProgressIndicator();
    }
    for (final entry in entries.value ?? <MobileWorkspaceDirectoryEntry>[]) {
      final path = entry.relativePath;
      final open = _expanded.contains(path);
      final menu = actions == null
          ? null
          : (Offset position) => unawaited(
              showContextMenu(
                context,
                position,
                fileMenu(
                  actions,
                  entry,
                  enabled: !_busy,
                  onSelected: (action) =>
                      unawaited(_act(actions, entry, action)),
                ),
              ),
            );
      yield HoldForMenu(
        key: ValueKey(path),
        onMenu: menu,
        child: GestureDetector(
          onSecondaryTapDown: menu == null
              ? null
              : (tap) => menu(tap.globalPosition),
          child: PathDraggable(
            path: path,
            icon: entry.isDirectory ? LucideIcons.folder : LucideIcons.file,
            child: ListTile(
              dense: true,
              visualDensity: .compact,
              contentPadding: EdgeInsets.only(left: indent),
              horizontalTitleGap: AleraTokens.space8,
              minLeadingWidth: AleraTokens.space16,
              leading: FileIcon(
                path: path,
                isDirectory: entry.isDirectory,
                isOpen: open,
              ),
              title: Text(entry.name, overflow: .ellipsis),
              trailing: actions == null
                  ? null
                  : FileMenu(
                      actions: actions,
                      entry: entry,
                      enabled: !_busy,
                      onSelected: (action) =>
                          unawaited(_act(actions, entry, action)),
                    ),
              onTap: () => entry.isDirectory
                  ? _expand(
                      () => open ? _expanded.remove(path) : _expanded.add(path),
                    )
                  : widget.onOpen(.new(path: path)),
            ),
          ),
        ),
      );
      if (entry.isDirectory && open) {
        yield* _rows(path, depth + 1, actions);
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final client = ref.watch(hostConnectionProvider(widget.runtimeId)).value;
    final actions = client == null
        ? null
        : WorkspaceFileActions(client: client, workspaceId: widget.workspaceId);
    final rows = _query.isEmpty
        ? _rows('', 0, actions).toList()
        : const <Widget>[];
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Padding(
          padding: const EdgeInsets.all(AleraTokens.space8),
          child: Row(
            children: [
              Expanded(
                child: TextField(
                  controller: _search,
                  onChanged: _searchLater,
                  decoration: InputDecoration(
                    hintText: context.tr('Search files by name'),
                    suffixIcon: _query.isEmpty
                        ? null
                        : IconButton(
                            tooltip: context.tr('Clear Search'),
                            onPressed: _clearSearch,
                            icon: const Icon(
                              LucideIcons.x,
                              size: AleraTokens.space16,
                            ),
                          ),
                  ),
                ),
              ),
              if (actions != null)
                FileMenu(
                  actions: actions,
                  entry: null,
                  enabled: !_busy,
                  onSelected: (action) =>
                      unawaited(_act(actions, null, action)),
                ),
              IconButton(
                tooltip: context.tr('Refresh Files'),
                onPressed: _refresh,
                icon: const Icon(
                  LucideIcons.refreshCw,
                  size: AleraTokens.space16,
                ),
              ),
            ],
          ),
        ),
        _busy
            ? const LinearProgressIndicator(minHeight: 1)
            : const Divider(height: 1),
        Expanded(
          child: _query.isNotEmpty
              ? FileSearchResults(
                  runtimeId: widget.runtimeId,
                  workspaceId: widget.workspaceId,
                  query: _query,
                  onOpen: widget.onOpen,
                )
              : rows.isEmpty
              ? AleraEmptyState(message: context.tr('This folder is empty.'))
              : ListView.builder(
                  itemCount: rows.length,
                  itemBuilder: (_, index) => rows[index],
                ),
        ),
      ],
    );
  }
}
