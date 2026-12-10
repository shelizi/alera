part of 'workspace_tabs_screen.dart';

typedef _GraphPerspective = ({
  MobileGitBranchScope scope,
  MobileGitSelectedBranch? branch,
  String? notice,
});

/// The desktop graph is a view of the registered repository, not a PTY.
/// Never interpret a desktop file or nested repository scope as root history.
class _DesktopGitHistoryTab extends ConsumerStatefulWidget {
  const _DesktopGitHistoryTab({
    super.key,
    required this.hostId,
    required this.workspace,
    required this.tab,
  });

  final String hostId;
  final WorkspaceSummary workspace;
  final WorkspaceTabSummary tab;

  @override
  ConsumerState<_DesktopGitHistoryTab> createState() =>
      _DesktopGitHistoryTabState();
}

class _DesktopGitHistoryTabState extends ConsumerState<_DesktopGitHistoryTab> {
  late Future<_GraphPerspective> _perspective;

  @override
  void initState() {
    super.initState();
    _perspective = _resolve();
  }

  Future<_GraphPerspective> _resolve() async {
    final payload = widget.tab.payload;
    final root = payload['gitDiffRoot'];
    final file = payload['gitHistoryFilePath'];
    if ((root != null && root != '' && root != '.') ||
        (file != null && file != '')) {
      throw StateError(
        'File history and nested repository graphs are not supported on mobile yet.',
      );
    }
    final client = await ref.read(
      hostConnectionControllerProvider(widget.hostId).future,
    );
    if (!mounted) throw StateError('Git Graph tab was closed.');
    if (!client.supportsWorkspaceGitHistory) {
      throw StateError('This Host does not support mobile Git history.');
    }
    final all = payload['gitHistoryAllBranches'] != false;
    final favorites = payload['gitHistoryFavoritesOnly'] == true;
    final selectedRef = payload['gitHistorySelectedRef'];
    final mergedFilter = payload['gitHistoryMergedBranchVisibility'];
    final notices = <String>[
      if (mergedFilter != null && mergedFilter != 'showAll')
        'The desktop merged-branch filter is not available on mobile.',
    ];
    var scope = favorites
        ? MobileGitBranchScope.favorites
        : all
        ? MobileGitBranchScope.all
        : MobileGitBranchScope.head;
    MobileGitSelectedBranch? branch;
    if (!all &&
        !favorites &&
        selectedRef is String &&
        selectedRef.isNotEmpty &&
        selectedRef != 'HEAD') {
      if (!client.supportsWorkspaceGitHistoryPaging) {
        throw StateError('Update the Host to open a saved branch perspective.');
      }
      final catalog = await client.loadWorkspaceGitHistoryPage(
        widget.workspace.id,
        scope: MobileGitBranchScope.all,
        limit: 1,
      );
      // Do not assume origin/* is remote: local branches may have that name.
      final matches = catalog.refs
          .where(
            (item) =>
                item.name == selectedRef ||
                (item.remote
                        ? 'refs/remotes/${item.name}'
                        : 'refs/heads/${item.name}') ==
                    selectedRef,
          )
          .toList();
      if (matches.length != 1) {
        throw StateError(
          'Saved branch "$selectedRef" is missing or ambiguous.',
        );
      }
      final match = matches.single;
      branch = MobileGitSelectedBranch(name: match.name, remote: match.remote);
      scope = MobileGitBranchScope.all;
    } else if (!client.supportsWorkspaceGitBranchHistory &&
        scope != MobileGitBranchScope.head) {
      scope = MobileGitBranchScope.head;
      notices.add('This Host supports HEAD history only.');
    }
    return (
      scope: scope,
      branch: branch,
      notice: notices.isEmpty ? null : notices.join(' '),
    );
  }

  @override
  Widget build(BuildContext context) {
    return FutureBuilder<_GraphPerspective>(
      future: _perspective,
      builder: (context, snapshot) {
        if (snapshot.connectionState != ConnectionState.done) {
          return const Center(child: CircularProgressIndicator());
        }
        if (snapshot.hasError) {
          return Center(
            child: Padding(
              padding: AleraTokens.contentPadding,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  const Icon(Icons.account_tree_outlined),
                  const SizedBox(height: 12),
                  Text(
                    'Could not open Git Graph: ${snapshot.error}',
                    textAlign: TextAlign.center,
                  ),
                  TextButton.icon(
                    icon: const Icon(Icons.refresh),
                    label: const Text('Retry'),
                    onPressed: () => setState(() => _perspective = _resolve()),
                  ),
                ],
              ),
            ),
          );
        }
        final perspective = snapshot.requireData;
        return WorkspaceGitHistoryScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspace.id,
          workspaceName: widget.workspace.name,
          embedded: true,
          initialScope: perspective.scope,
          initialBranch: perspective.branch,
          scopeNotice: perspective.notice,
          visitScope: widget.tab.id,
        );
      },
    );
  }
}
