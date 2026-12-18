part of 'workspace_tabs_screen.dart';

typedef _GraphPerspective = ({
  MobileGitBranchScope scope,
  MobileGitSelectedBranch? branch,
  String? notice,
  MobileGitInitialHistory? initialHistory,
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
  _GraphPerspective? _preview;
  Future<MobileGitInitialHistory?>? _previewRevalidation;
  MobileGitHistoryTiming? _loadTiming;

  @override
  void initState() {
    super.initState();
    _beginResolve();
  }

  MobileGitReadKey _savedBranchKey(String savedRef) => (
    host: widget.hostId,
    workspace: widget.workspace.id,
    view: 'history',
    perspective: ('savedBranch', savedRef, 60),
  );

  _GraphPerspective? _cachedPerspective() {
    final payload = widget.tab.payload;
    final root = payload['gitDiffRoot'];
    final file = payload['gitHistoryFilePath'];
    final savedRef = payload['gitHistorySelectedRef'];
    if ((root != null && root != '' && root != '.') ||
        (file != null && file != '') ||
        payload['gitHistoryAllBranches'] != false ||
        payload['gitHistoryFavoritesOnly'] == true ||
        savedRef is! String ||
        savedRef.isEmpty ||
        savedRef == 'HEAD') {
      return null;
    }
    final client = ref
        .read(hostConnectionControllerProvider(widget.hostId))
        .asData
        ?.value;
    if (client == null || !client.supportsWorkspaceGitSavedBranchHistory) {
      return null;
    }
    final key = _savedBranchKey(savedRef);
    final history = ref
        .read(mobileGitReadCacheProvider)
        .peek<MobileWorkspaceGitHistory>(key, client);
    final branch = history?.selectedBranch;
    if (history == null ||
        branch == null ||
        !history.paged ||
        history.unchanged ||
        history.branchScope != 'all' ||
        history.selectedTag != null ||
        (savedRef != branch.name &&
            savedRef !=
                '${branch.remote ? 'refs/remotes/' : 'refs/heads/'}${branch.name}')) {
      return null;
    }
    final mergedFilter = payload['gitHistoryMergedBranchVisibility'];
    return (
      scope: MobileGitBranchScope.all,
      branch: branch,
      notice: mergedFilter != null && mergedFilter != 'showAll'
          ? 'The desktop merged-branch filter is not available on mobile.'
          : null,
      initialHistory: (key: key, source: client, history: history),
    );
  }

  void _beginResolve() {
    final timing = ref.read(mobileGitHistoryPerfProvider)?.begin('graphOpen');
    _loadTiming = timing;
    _preview = _cachedPerspective();
    var future = _resolve(timing);
    if (timing != null) {
      future = future.then(
        (value) => value,
        onError: (Object error, StackTrace trace) {
          timing.fail();
          Error.throwWithStackTrace(error, trace);
        },
      );
    }
    _perspective = future;
    // Only the matching cache entry can paint while this request is pending.
    // The child waits on the same resolver, not a second Host read.
    // Map errors to null for the child; the parent shows the original error.
    _previewRevalidation = _preview == null
        ? null
        : future.then<MobileGitInitialHistory?>(
            (result) {
              if (identical(_perspective, future)) _preview = null;
              return result.initialHistory;
            },
            onError: (Object error, StackTrace trace) {
              if (identical(_perspective, future)) _preview = null;
              return null;
            },
          );
  }

  Future<_GraphPerspective> _resolve(MobileGitHistoryTiming? timing) async {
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
    MobileGitInitialHistory? initialHistory;
    if (!all &&
        !favorites &&
        selectedRef is String &&
        selectedRef.isNotEmpty &&
        selectedRef != 'HEAD') {
      if (!client.supportsWorkspaceGitHistoryPaging) {
        throw StateError('Update the Host to open a saved branch perspective.');
      }
      if (client.supportsWorkspaceGitSavedBranchHistory) {
        final key = _savedBranchKey(selectedRef);
        final cache = ref.read(mobileGitReadCacheProvider);
        final previous = cache.peek<MobileWorkspaceGitHistory>(key, client);
        final previousBranch = previous?.selectedBranch;
        // Resolve the saved name again before confirming its cached prefix.
        // A moved or ambiguous shorthand must not reuse another branch.
        final refreshBase =
            previous != null &&
                previous.paged &&
                !previous.unchanged &&
                previous.branchScope == 'all' &&
                previous.selectedTag == null &&
                previousBranch != null &&
                (selectedRef == previousBranch.name ||
                    selectedRef ==
                        '${previousBranch.remote ? 'refs/remotes/' : 'refs/heads/'}${previousBranch.name}') &&
                previous.snapshot != null &&
                previous.snapshot!.count == previous.commits.length &&
                client.supportsWorkspaceGitSavedBranchRefresh
            ? previous
            : null;
        final history = await timing.timeShared(
          () => cache.load<MobileWorkspaceGitHistory>(
            key,
            client,
            () async => reuseMobileGitHistoryRows(
              previous,
              await timing.timeClient(
                () => refreshBase != null
                    ? client.refreshWorkspaceGitSavedBranchHistory(
                        key.workspace,
                        selectedRef,
                        previous: refreshBase,
                      )
                    : client.loadWorkspaceGitSavedBranchHistory(
                        key.workspace,
                        selectedRef,
                      ),
              ),
            ),
            joinInitial: true,
            discardOnError: true,
          ),
        );
        if (!mounted ||
            widget.hostId != key.host ||
            widget.workspace.id != key.workspace ||
            !identical(
              ref
                  .read(hostConnectionControllerProvider(key.host))
                  .asData
                  ?.value,
              client,
            ) ||
            history.selectedBranch == null) {
          throw StateError('Saved Git Graph connection changed.');
        }
        branch = history.selectedBranch;
        initialHistory = (key: key, source: client, history: history);
      } else {
        final catalog = await timing.timeClient(
          () => client.loadWorkspaceGitHistoryPage(
            widget.workspace.id,
            scope: MobileGitBranchScope.all,
            limit: 1,
          ),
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
        branch = MobileGitSelectedBranch(
          name: match.name,
          remote: match.remote,
        );
      }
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
      initialHistory: initialHistory,
    );
  }

  @override
  Widget build(BuildContext context) {
    // The resolver may outlive the transition from another tab. Keep the
    // auto-disposed connection alive until the history child takes over.
    final client = ref
        .watch(hostConnectionControllerProvider(widget.hostId))
        .asData
        ?.value;
    return FutureBuilder<_GraphPerspective>(
      future: _perspective,
      builder: (context, snapshot) {
        final waiting = snapshot.connectionState != ConnectionState.done;
        final preview = _preview;
        if (waiting &&
            (preview == null ||
                !identical(preview.initialHistory?.source, client))) {
          return const Center(child: CircularProgressIndicator());
        }
        if (!waiting && snapshot.hasError) {
          return Center(
            child: Padding(
              padding: AleraTokens.contentPadding,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  const Icon(Icons.account_tree_outlined),
                  const SizedBox(height: 12),
                  Text(
                    mobileText(context, 'Could not open Git Graph: {error}', {
                      'error': snapshot.error.toString(),
                    }),
                    textAlign: TextAlign.center,
                  ),
                  TextButton.icon(
                    icon: const Icon(Icons.refresh),
                    label: const MobileText('Retry'),
                    onPressed: () => setState(_beginResolve),
                  ),
                ],
              ),
            ),
          );
        }
        final perspective = waiting ? preview! : snapshot.requireData;
        // A changed resolution (e.g. local branch removed, remote now
        // unique) gets a new child instead of relabelling cached commits.
        // While verifying, the cached child is presentation-only.
        return ExcludeFocus(
          excluding: waiting,
          child: IgnorePointer(
            ignoring: waiting,
            child: WorkspaceGitHistoryScreen(
              key: ValueKey((
                perspective.scope,
                perspective.branch?.name,
                perspective.branch?.remote,
                perspective.initialHistory?.source,
              )),
              hostId: widget.hostId,
              workspaceId: widget.workspace.id,
              workspaceName: widget.workspace.name,
              embedded: true,
              initialScope: perspective.scope,
              initialBranch: perspective.branch,
              initialHistory: perspective.initialHistory,
              initialRevalidation: waiting ? _previewRevalidation : null,
              initialTiming: _loadTiming,
              scopeNotice: perspective.notice,
              visitScope: widget.tab.id,
            ),
          ),
        );
      },
    );
  }
}
