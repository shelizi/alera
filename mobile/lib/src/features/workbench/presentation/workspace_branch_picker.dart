import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/design_system/icons/alera_icons.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';
import 'package:flutter/material.dart';

/// Only offer local branches here. Managed workspaces cannot reuse a remote ref.
List<String> findWorkspaceBranches(
  Iterable<String> localBranches,
  String query,
) {
  final needle = query.trim().toLowerCase();
  final matches = <String>{
    for (final branch in localBranches)
      if (branch.trim().isNotEmpty && branch.toLowerCase().contains(needle))
        branch,
  }.toList();
  matches.sort((a, b) {
    final order = a.toLowerCase().compareTo(b.toLowerCase());
    return order == 0 ? a.compareTo(b) : order;
  });
  return matches;
}

WorkspaceSummary? findExistingBranchWorkspace(
  Iterable<WorkspaceSummary> workspaces,
  String projectId,
  String branch,
) {
  for (final workspace in workspaces) {
    if (workspace.projectId == projectId &&
        workspace.branch == branch &&
        !workspace.isArchived &&
        workspace.status == 'active') {
      return workspace;
    }
  }
  return null;
}

class const WorkspaceBranchTreeRow({
  required final String path,
  required final String label,
  required final int depth,
  required final bool folder,
});

class _BranchNode {
  final children = <String, _BranchNode>{};
  String? branch;
}

/// Tree rows are a projection of full branch names. Searching expands only
/// matching paths without changing the user's persisted expansion state.
List<WorkspaceBranchTreeRow> buildWorkspaceBranchTree(
  Iterable<String> localBranches, {
  required String query,
  required Set<String> expandedFolders,
}) {
  final root = _BranchNode();
  for (final branch in findWorkspaceBranches(localBranches, query)) {
    var node = root;
    for (final segment in branch.split('/')) {
      node = node.children.putIfAbsent(segment, _BranchNode.new);
    }
    node.branch = branch;
  }

  final rows = <WorkspaceBranchTreeRow>[];
  final revealMatches = query.trim().isNotEmpty;
  void visit(_BranchNode node, String prefix, int depth) {
    for (final folder in [true, false]) {
      for (final entry in node.children.entries) {
        final path = prefix.isEmpty ? entry.key : '$prefix/${entry.key}';
        final child = entry.value;
        if (folder && child.children.isNotEmpty) {
          rows.add(
            WorkspaceBranchTreeRow(
              path: path,
              label: entry.key,
              depth: depth,
              folder: true,
            ),
          );
          if (revealMatches || expandedFolders.contains(path)) {
            visit(child, path, depth + 1);
          }
        } else if (!folder && child.branch != null) {
          rows.add(
            WorkspaceBranchTreeRow(
              path: child.branch!,
              label: entry.key,
              depth: depth,
              folder: false,
            ),
          );
        }
      }
    }
  }

  visit(root, '', 0);
  return rows;
}

Future<String?> chooseWorkspaceBranch(
  BuildContext context, {
  required String projectId,
  required List<String> localBranches,
  required List<WorkspaceSummary> workspaces,
  String? currentBranch,
  MobileProjectBranchFavoritesClient? favoritesClient,
  bool switchInPlace = false,
}) {
  return Navigator.of(context).push<String>(
    MaterialPageRoute(
      builder: (_) => WorkspaceBranchPickerScreen(
        projectId: projectId,
        localBranches: localBranches,
        workspaces: workspaces,
        currentBranch: currentBranch,
        favoritesClient: favoritesClient,
        switchInPlace: switchInPlace,
      ),
    ),
  );
}

class const WorkspaceBranchPickerScreen({
  super.key,
  required final String projectId,
  required final List<String> localBranches,
  required final List<WorkspaceSummary> workspaces,
  final String? currentBranch,
  final MobileProjectBranchFavoritesClient? favoritesClient,
  final bool switchInPlace = false,
}) extends StatefulWidget {
  @override
  State<WorkspaceBranchPickerScreen> createState() =>
      _WorkspaceBranchPickerScreenState();
}

class _WorkspaceBranchPickerScreenState
    extends State<WorkspaceBranchPickerScreen> {
  final _expanded = <String>{};
  String _query = '';
  MobileProjectBranchFavorites? _favorites;
  bool _loading = false;
  bool _saving = false;
  bool _favoritesOnly = false;
  String? _error;
  StreamSubscription<MobileRuntimeEvent>? _changes;

  MobileProjectBranchFavoritesClient? get _client {
    final client = widget.favoritesClient;
    return client?.supportsProjectGitFavorites == true ? client : null;
  }

  @override
  void initState() {
    super.initState();
    final segments = widget.currentBranch?.split('/') ?? [];
    for (var index = 1; index < segments.length; index++) {
      _expanded.add(segments.take(index).join('/'));
    }
    final client = _client;
    if (client == null) return;
    _refreshFavorites();
    if (client is MobileWorkspaceClient) {
      _changes = (client as MobileWorkspaceClient).events.listen((event) {
        if (event.name == 'gitFavoritesChanged') unawaited(_follow(client));
      });
    }
  }

  @override
  void dispose() {
    unawaited(_changes?.cancel());
    super.dispose();
  }

  /// Shows what another app or an Agent changed. After an error the user
  /// refreshes, so that the message stays readable.
  Future<void> _follow(MobileProjectBranchFavoritesClient client) async {
    if (_error != null) return;
    try {
      final result = await client.loadProjectGitFavorites(widget.projectId);
      if (mounted && _error == null) setState(() => _favorites = result);
    } on Object {
      // What is shown stays, and a change based on it is still checked.
    }
  }

  Future<void> _refreshFavorites() async {
    final client = _client;
    if (client == null || _loading || _saving) return;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final result = await client.loadProjectGitFavorites(widget.projectId);
      if (mounted) setState(() => _favorites = result);
    } on Object {
      if (mounted) {
        setState(() {
          _favorites = null;
          _favoritesOnly = false;
          _error = 'Could not load shared favorites. Refresh to retry.';
        });
      }
    } finally {
      if (mounted) setState(() => _loading = false);
    }
  }

  Future<void> _toggleFavorite(String branch) async {
    final client = _client;
    final expected = _favorites;
    if (client == null || expected == null || _loading || _saving) return;
    // Preserve other desktop favorites, including refs unavailable on this
    // phone. Never overwrite with only the visible local branch list.
    final next = [...expected.branches];
    if (!next.remove(branch)) next.add(branch);
    if (next.length > 80) {
      setState(() => _error = 'The Host supports up to 80 favorite branches.');
      return;
    }
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      final result = await client.compareAndSetProjectGitFavorites(
        projectId: widget.projectId,
        expected: expected,
        value: next,
      );
      if (mounted) setState(() => _favorites = result);
    } on Object {
      // A conflict or ambiguous network failure must not silently overwrite
      // newer desktop changes. Disable editing until a fresh snapshot exists.
      if (mounted) {
        setState(() {
          _favorites = null;
          _favoritesOnly = false;
          _error = 'Favorite change not confirmed. Refresh before retrying.';
        });
      }
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  Widget _branchTile(
    String branch,
    String label,
    int depth, {
    required bool shortcut,
    required Map<String, WorkspaceSummary> existing,
    required Set<String> favorites,
  }) {
    final workspace = existing[branch];
    final current = widget.currentBranch == branch;
    final favorite = favorites.contains(branch);
    final blocked = widget.switchInPlace && (current || workspace != null);
    return ListTile(
      key: ValueKey('${shortcut ? 'favorite' : 'branch'}-$branch'),
      contentPadding: EdgeInsets.only(
        left: AleraTokens.space12 + depth.clamp(0, 8) * 14.0,
        right: AleraTokens.space8,
      ),
      leading: Icon(
        current ? Icons.check_circle_outline : AleraIcons.gitBranch,
      ),
      title: Text(label, maxLines: 1, overflow: .ellipsis),
      subtitle: Text(
        current
            ? mobileText(context, 'Current branch')
            : widget.switchInPlace
            ? workspace == null
                  ? mobileText(context, 'Switch current workspace')
                  : mobileText(
                      context,
                      workspace.isArchived
                          ? 'In use: {name} (archived)'
                          : 'In use: {name}',
                      {'name': workspace.name},
                    )
            : workspace == null
            ? mobileText(context, 'Open in a new workspace')
            : mobileText(context, 'Open existing workspace: {name}', {
                'name': workspace.name,
              }),
        maxLines: 1,
        overflow: .ellipsis,
      ),
      trailing: _client == null
          ? null
          : IconButton(
              tooltip: favorite
                  ? mobileText(context, 'Remove favorite {branch}', {
                      'branch': branch,
                    })
                  : mobileText(context, 'Favorite {branch}', {
                      'branch': branch,
                    }),
              icon: Icon(favorite ? Icons.star : Icons.star_border),
              onPressed: _favorites == null || _saving || _loading
                  ? null
                  : () => _toggleFavorite(branch),
            ),
      onTap: _saving || blocked
          ? null
          : () => Navigator.of(context).pop(branch),
    );
  }

  @override
  Widget build(BuildContext context) {
    final favorites = _favorites?.branches.toSet() ?? const <String>{};
    final matching = findWorkspaceBranches(widget.localBranches, _query);
    final pinned = matching.where(favorites.contains).toList();
    final rows = buildWorkspaceBranchTree(
      matching,
      query: _query,
      expandedFolders: _expanded,
    );
    final existing = <String, WorkspaceSummary>{};
    for (final workspace in widget.workspaces) {
      if (workspace.projectId == widget.projectId &&
          (widget.switchInPlace || !workspace.isArchived) &&
          workspace.status == 'active' &&
          workspace.branch != null) {
        existing.putIfAbsent(workspace.branch!, () => workspace);
      }
    }
    final search = _query.trim().isNotEmpty;
    final showPinned = pinned.isNotEmpty && (!search || _favoritesOnly);
    final showTree = !_favoritesOnly;
    final children = <Object>[
      if (showPinned) 'Favorite branches',
      if (showPinned) ...pinned,
      if (showTree) 'Local branches',
      if (showTree) ...rows,
    ];
    return Scaffold(
      appBar: AppBar(
        title: Text(
          widget.switchInPlace
              ? mobileText(context, 'Switch Branch in Place')
              : mobileText(context, 'Open Another Branch'),
        ),
        actions: [
          if (_client != null)
            IconButton(
              tooltip: mobileText(context, 'Refresh shared favorites'),
              onPressed: _loading || _saving ? null : _refreshFavorites,
              icon: const Icon(Icons.refresh),
            ),
        ],
      ),
      body: SafeArea(
        child: Column(
          children: [
            Padding(
              padding: AleraTokens.contentPadding,
              child: AleraSearchField(
                hintText: mobileText(context, 'Search local branches'),
                dense: true,
                onChanged: (query) => setState(() => _query = query),
              ),
            ),
            if (_loading || _saving) const LinearProgressIndicator(),
            if (_error != null)
              Padding(
                padding: AleraTokens.contentPadding,
                child: Text(
                  mobileText(context, _error!),
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
              ),
            if (_favorites != null)
              Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: AleraTokens.space12,
                ),
                child: Row(
                  children: [
                    FilterChip(
                      label: const MobileText('Favorites only'),
                      selected: _favoritesOnly,
                      onSelected: _saving
                          ? null
                          : (value) => setState(() => _favoritesOnly = value),
                    ),
                    const Spacer(),
                    Text(
                      mobileText(
                        context,
                        '{favorites} favorites · {branches} branches',
                        {
                          'favorites': pinned.length,
                          'branches': matching.length,
                        },
                      ),
                    ),
                  ],
                ),
              ),
            Expanded(
              child: (matching.isEmpty || (_favoritesOnly && pinned.isEmpty))
                  ? const Center(
                      child: MobileText('No matching local branches'),
                    )
                  : ListView.builder(
                      keyboardDismissBehavior:
                          ScrollViewKeyboardDismissBehavior.onDrag,
                      itemCount: children.length,
                      itemBuilder: (context, index) {
                        final item = children[index];
                        if (item is String) {
                          if (item == 'Favorite branches' ||
                              item == 'Local branches') {
                            // Section rows cannot collide with Git ref names
                            // because valid refs cannot contain spaces.
                            return Padding(
                              padding: AleraTokens.contentPadding,
                              child: MobileText(
                                item,
                                style: Theme.of(context).textTheme.titleSmall,
                              ),
                            );
                          }
                          return _branchTile(
                            item,
                            item,
                            0,
                            shortcut: true,
                            existing: existing,
                            favorites: favorites,
                          );
                        }
                        final row = item as WorkspaceBranchTreeRow;
                        if (!row.folder) {
                          return _branchTile(
                            row.path,
                            row.label,
                            row.depth,
                            shortcut: false,
                            existing: existing,
                            favorites: favorites,
                          );
                        }
                        final open = search || _expanded.contains(row.path);
                        return ListTile(
                          key: ValueKey('folder-${row.path}'),
                          contentPadding: EdgeInsets.only(
                            left:
                                AleraTokens.space12 +
                                row.depth.clamp(0, 8) * 14.0,
                          ),
                          leading: Icon(
                            open ? Icons.folder_open : Icons.folder_outlined,
                          ),
                          title: Text(row.label),
                          trailing: Icon(
                            open ? Icons.expand_less : Icons.expand_more,
                          ),
                          onTap: search
                              ? null
                              : () => setState(() {
                                  if (!_expanded.remove(row.path)) {
                                    _expanded.add(row.path);
                                  }
                                }),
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
