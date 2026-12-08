import 'package:alera_mobile/src/features/workbench/infra/local_workspace_directory_places_repository.dart';
import 'package:flutter/material.dart';

/// Local navigation shortcuts. Choosing a path still requires a live listing
/// on the paired Host; these rows never imply that a saved folder still exists.
class WorkspaceDirectoryPlacesSheet extends StatefulWidget {
  const WorkspaceDirectoryPlacesSheet({
    super.key,
    required this.initialPlaces,
    required this.directory,
    required this.onChange,
    this.onOpenNestedGit,
  });

  final WorkspaceDirectoryPlaces initialPlaces;
  final String directory;
  final VoidCallback? onOpenNestedGit;
  final Future<WorkspaceDirectoryPlaces?> Function(
    WorkspaceDirectoryPlaces Function(WorkspaceDirectoryPlaces),
  ) onChange;

  @override
  State<WorkspaceDirectoryPlacesSheet> createState() => _WorkspaceDirectoryPlacesSheetState();
}

class _WorkspaceDirectoryPlacesSheetState extends State<WorkspaceDirectoryPlacesSheet> {
  late WorkspaceDirectoryPlaces _places = widget.initialPlaces;
  bool _saving = false;
  bool _failed = false;

  Future<void> _change(WorkspaceDirectoryPlaces Function(WorkspaceDirectoryPlaces) update) async {
    if (_saving) return;
    setState(() {
      _saving = true;
      _failed = false;
    });
    final result = await widget.onChange(update);
    if (!mounted) return;
    setState(() {
      _saving = false;
      _failed = result == null;
      if (result != null) _places = result;
    });
  }

  Widget _place(String path, {required bool favorite}) {
    final selected = path == widget.directory;
    return ListTile(
      key: ValueKey('directory-${favorite ? 'favorite' : 'recent'}:$path'),
      selected: selected,
      leading: Icon(favorite ? Icons.star_outline : Icons.history),
      title: Text(path.split('/').last, maxLines: 1, overflow: TextOverflow.ellipsis),
      subtitle: Text('/$path', maxLines: 2, overflow: TextOverflow.ellipsis),
      onTap: _saving ? null : () => Navigator.of(context).pop(path),
      trailing: IconButton(
        tooltip: favorite ? 'Remove favorite $path' : 'Remove recent $path',
        icon: Icon(favorite ? Icons.star : Icons.close),
        onPressed: _saving ? null : () => _change(
          (places) => favorite
              ? (places.favorites.contains(path) ? places.toggleFavorite(path) : places)
              : places.removeRecent(path),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) => SafeArea(
    child: FractionallySizedBox(
      heightFactor: 0.80,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(16, 8, 8, 0),
            child: Row(
              children: [
                Expanded(child: Text('Folder places', style: Theme.of(context).textTheme.titleLarge)),
                IconButton(
                  tooltip: 'Close folder places',
                  icon: const Icon(Icons.close),
                  onPressed: () => Navigator.of(context).pop(),
                ),
              ],
            ),
          ),
          if (_saving) const LinearProgressIndicator(),
          if (_failed)
            const Padding(
              padding: EdgeInsets.symmetric(horizontal: 16, vertical: 8),
              child: Text('Could not save folder places. Try again.'),
            ),
          Expanded(
            child: ListView(
              children: [
                ListTile(
                  key: const ValueKey('directory-place-root'),
                  leading: const Icon(Icons.home_outlined),
                  title: const Text('Workspace root'),
                  selected: widget.directory.isEmpty,
                  onTap: _saving ? null : () => Navigator.of(context).pop(''),
                ),
                const Divider(),
                if (_places.lastNestedGitRoot != null && widget.onOpenNestedGit != null) ...[
                  ListTile(
                    key: const ValueKey('directory-place-nested-git'),
                    leading: const Icon(Icons.account_tree_outlined),
                    title: const Text('Last nested repository'),
                    subtitle: Text('/${_places.lastNestedGitRoot}', maxLines: 2, overflow: TextOverflow.ellipsis),
                    onTap: _saving ? null : () {
                      widget.onOpenNestedGit!();
                      Navigator.of(context).pop();
                    },
                    trailing: IconButton(
                      tooltip: 'Forget last nested repository',
                      icon: const Icon(Icons.close),
                      onPressed: _saving ? null : () => _change((places) => places.selectNestedGitRoot(null)),
                    ),
                  ),
                  const Divider(),
                ],
                Padding(
                  padding: const EdgeInsets.fromLTRB(16, 8, 16, 4),
                  child: Text('Favorites (${_places.favorites.length}/${WorkspaceDirectoryPlaces.favoriteLimit})',
                      style: Theme.of(context).textTheme.titleSmall),
                ),
                if (_places.favorites.isEmpty)
                  const Padding(
                    padding: EdgeInsets.fromLTRB(16, 4, 16, 12),
                    child: Text('Star a folder from its breadcrumb to keep it here.'),
                  ),
                for (final path in _places.favorites) _place(path, favorite: true),
                const Divider(),
                Padding(
                  padding: const EdgeInsets.fromLTRB(16, 4, 8, 0),
                  child: Row(
                    children: [
                      Expanded(child: Text('Recent folders', style: Theme.of(context).textTheme.titleSmall)),
                      TextButton(
                        onPressed: _saving || _places.recent.isEmpty ? null : () => _change((places) => places.clearRecent()),
                        child: const Text('Clear recent'),
                      ),
                    ],
                  ),
                ),
                if (_places.recent.isEmpty)
                  const Padding(
                    padding: EdgeInsets.fromLTRB(16, 4, 16, 12),
                    child: Text('Verified folders appear here after you open them.'),
                  ),
                for (final path in _places.recent) _place(path, favorite: false),
              ],
            ),
          ),
        ],
      ),
    ),
  );
}
