import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_place.dart';
import 'package:alera_web/src/features/workbench/presentation/file_search_results.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// File tree with search by name. A folder is read from the Host when it is expanded.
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

  final _expanded = <String>{};
  final _search = TextEditingController();
  Timer? _typing;
  String _query = '';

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

  void _clearSearch() {
    _typing?.cancel();
    _search.clear();
    setState(() => _query = '');
  }

  // Switching to Changes and back must not collapse the tree.
  @override
  bool get wantKeepAlive => true;

  /// Flat rows, so that only the visible part of a large tree is built.
  Iterable<Widget> _rows(String folder, int depth) sync* {
    final entries = ref.watch(
      workspaceDirectoryProvider(widget.runtimeId, widget.workspaceId, folder),
    );
    final indent = AleraTokens.space12 * (depth + 1);
    if (entries.hasError && !entries.isLoading) {
      yield Padding(
        padding: EdgeInsets.only(left: indent, right: AleraTokens.space8),
        child: Text('${entries.error}'),
      );
    }
    if (!entries.hasValue && entries.isLoading) {
      yield const LinearProgressIndicator();
    }
    for (final entry in entries.value ?? <MobileWorkspaceDirectoryEntry>[]) {
      final path = entry.relativePath;
      final open = _expanded.contains(path);
      yield ListTile(
        key: ValueKey(path),
        dense: true,
        visualDensity: .compact,
        contentPadding: EdgeInsets.only(left: indent),
        horizontalTitleGap: AleraTokens.space8,
        minLeadingWidth: AleraTokens.space16,
        leading: Icon(
          !entry.isDirectory
              ? LucideIcons.file
              : open
              ? LucideIcons.folderOpen
              : LucideIcons.folder,
          size: AleraTokens.space16,
        ),
        title: Text(entry.name, overflow: .ellipsis),
        onTap: () => entry.isDirectory
            ? setState(
                () => open ? _expanded.remove(path) : _expanded.add(path),
              )
            : widget.onOpen(.new(path: path)),
      );
      if (entry.isDirectory && open) yield* _rows(path, depth + 1);
    }
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final rows = _query.isEmpty ? _rows('', 0).toList() : const <Widget>[];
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
                    hintText: 'Search files',
                    suffixIcon: _query.isEmpty
                        ? null
                        : IconButton(
                            tooltip: 'Clear Search',
                            onPressed: _clearSearch,
                            icon: const Icon(
                              LucideIcons.x,
                              size: AleraTokens.space16,
                            ),
                          ),
                  ),
                ),
              ),
              IconButton(
                tooltip: 'Refresh Files',
                onPressed: () => ref
                  ..invalidate(workspaceDirectoryProvider)
                  ..invalidate(workspaceFileIndexProvider),
                icon: const Icon(
                  LucideIcons.refreshCw,
                  size: AleraTokens.space16,
                ),
              ),
            ],
          ),
        ),
        const Divider(height: 1),
        Expanded(
          child: _query.isNotEmpty
              ? FileSearchResults(
                  runtimeId: widget.runtimeId,
                  workspaceId: widget.workspaceId,
                  query: _query,
                  onOpen: widget.onOpen,
                )
              : rows.isEmpty
              ? const AleraEmptyState(message: 'This folder is empty.')
              : ListView.builder(
                  itemCount: rows.length,
                  itemBuilder: (_, index) => rows[index],
                ),
        ),
      ],
    );
  }
}
