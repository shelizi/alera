import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_branch_management.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_integration.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_read_only_branches.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_integration_screen.dart';
import 'package:alera_mobile/src/features/runtime/domain/project_summary.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/deferred_workspace_setup_launcher.dart';
import 'package:alera_mobile/src/features/terminal/application/terminal_providers.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_browse_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_read_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_list_projection.dart';
import 'package:alera_mobile/src/features/workbench/application/workspace_list_controller.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_compare_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_archive_screen.dart';
import 'package:alera_mobile/src/features/terminal/presentation/workspace_tabs_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_history_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

class WorkspaceGitBranchManagerScreen extends ConsumerStatefulWidget {
  const WorkspaceGitBranchManagerScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    this.workspaceName,
  });
  final String hostId;
  final String workspaceId;
  final String? workspaceName;

  @override
  ConsumerState<WorkspaceGitBranchManagerScreen> createState() =>
      _WorkspaceGitBranchManagerScreenState();
}

class _WorkspaceGitBranchManagerScreenState
    extends ConsumerState<WorkspaceGitBranchManagerScreen> {
  static final Logger _logger = Logger('WorkspaceGitBranchManagerScreen');
  final _query = TextEditingController();
  final _projectionCache = MobileGitBranchProjectionCache();
  MobileGitBranchFilter _filter = MobileGitBranchFilter.all;
  bool _remote = false;
  bool _favoritesOnly = false;
  MobileProjectBranchFavorites? _favorites;
  bool _favoriteBusy = false;
  String? _favoriteNotice;
  MobileWorkspaceClient? _followed;
  StreamSubscription<MobileRuntimeEvent>? _favoriteChanges;
  MobileLocalBranchCatalog? _catalog;
  (String, String, List<MobileReadOnlyLocalBranch>)? _readOnly;
  MobileWorkspaceClient? _connection;
  Widget? _notice;
  bool _loading = true;
  bool _reviewing = false;
  bool _mutating = false;
  bool _fresh = false;
  int _loadGeneration = 0;
  late final _readCache = ref.read(mobileGitReadCacheProvider);
  MobileGitReadKey get _cacheKey => (
    host: widget.hostId,
    workspace: widget.workspaceId,
    view: 'branches',
    perspective: null,
  );

  bool get _requestBusy => _loading || _reviewing || _mutating || _favoriteBusy;
  bool get _busy => _requestBusy || !_fresh;

  MobileProjectBranchFavoritesClient? _favoriteClient(
    MobileWorkspaceClient? connection,
  ) {
    if (connection is MobileProjectBranchFavoritesClient) {
      final client = connection as MobileProjectBranchFavoritesClient;
      if (client.supportsProjectGitFavorites) return client;
    }
    return null;
  }

  bool _current(MobileWorkspaceClient connection) =>
      mounted &&
      identical(
        ref.read(workspaceClientProvider(widget.hostId)).asData?.value,
        connection,
      );

  @override
  void initState() {
    super.initState();
    final connection = ref
        .read(workspaceClientProvider(widget.hostId))
        .asData
        ?.value;
    final cached = _readCache.peek<MobileLocalBranchCatalog>(
      _cacheKey,
      connection,
    );
    if (cached != null) {
      _catalog = cached;
      _connection = connection;
    }
    unawaited(_reload(initial: true));
  }

  @override
  void dispose() {
    unawaited(_favoriteChanges?.cancel());
    _query.dispose();
    super.dispose();
  }

  Future<void> _reload({bool initial = false}) async {
    final generation = ++_loadGeneration;
    final hostId = widget.hostId;
    final workspaceId = widget.workspaceId;
    final cacheKey = _cacheKey;
    bool sameLoad() =>
        mounted &&
        generation == _loadGeneration &&
        hostId == widget.hostId &&
        workspaceId == widget.workspaceId;
    MobileWorkspaceClient? attempted;
    setState(() {
      _loading = true;
      _fresh = false;
      _readOnly = null;
      // Preserve the visible list and search state while verifying the Host.
      // A retired connection is hidden by build's identity check.
      _notice = null;
      _favorites = null;
      _favoriteNotice = null;
    });
    try {
      final connection = await ref.read(workspaceClientProvider(hostId).future);
      attempted = connection;
      if (!_current(connection) ||
          !sameLoad() ||
          connection is! MobileWorkspaceGitBranchManageClient ||
          !(connection as MobileWorkspaceGitBranchManageClient)
              .supportsWorkspaceGitBranchManage) {
        throw StateError('Branch management unavailable');
      }
      final previous = identical(_connection, connection)
          ? _catalog
          : _readCache.peek<MobileLocalBranchCatalog>(cacheKey, connection);
      final catalog = await _readCache.load<MobileLocalBranchCatalog>(
        cacheKey,
        connection,
        () async {
          final result =
              await (connection as MobileWorkspaceGitBranchManageClient)
                  .loadWorkspaceGitBranches(workspaceId);
          if (result.workspaceId != workspaceId) {
            throw StateError('Workspace changed');
          }
          return reuseMobileGitBranchRows(previous, result);
        },
        joinInitial: initial,
      );
      if (!_current(connection) ||
          !sameLoad() ||
          catalog.workspaceId != workspaceId) {
        throw StateError('Workspace changed');
      }
      setState(() {
        _catalog = catalog;
        _connection = connection;
        _fresh = true;
        _loading = false;
        if (catalog.remoteItems == null) _remote = false;
      });
      // Favorites are decorations and must not hold branch actions hostage.
      final favoritesClient = _favoriteClient(connection);
      if (favoritesClient != null) {
        _followFavorites(connection);
        unawaited(
          _loadFavorites(connection, catalog, favoritesClient, generation),
        );
      } else {
        setState(() => _favoritesOnly = false);
      }
    } on Object catch (error) {
      final connection = attempted;
      if (error is MobileGitBranchManagementState &&
          sameLoad() &&
          connection != null &&
          _current(connection) &&
          connection is MobileWorkspaceReadOnlyBranchClient) {
        final reader = connection as MobileWorkspaceReadOnlyBranchClient;
        if (reader.supportsWorkspaceReadOnlyBranches) {
          try {
            final branches = await reader.loadWorkspaceReadOnlyBranches(
              workspaceId,
            );
            if (!sameLoad() || !_current(connection)) return;
            setState(() {
              _readOnly = (hostId, workspaceId, branches);
              _catalog = null;
              _connection = connection;
              _remote = false;
              _favoritesOnly = false;
            });
            return;
          } on Object catch (previewError) {
            _logger.warning(
              'Could not read local branch refs (${previewError.runtimeType})',
            );
          }
        }
      }
      _logger.warning('Could not load local branches (${error.runtimeType})');
      if (sameLoad()) {
        setState(() {
          _fresh = false;
          _notice = error is MobileGitBranchManagementState
              ? const MobileText(
                  'Branch changed or could not be verified. Refresh branches.',
                )
              : const MobileText(
                  'Could not load local branches. Check the paired Host and refresh.',
                );
          _favoritesOnly = false;
        });
      }
    } finally {
      if (sameLoad() && _loading) {
        setState(() => _loading = false);
      }
    }
  }

  Future<void> _loadFavorites(
    MobileWorkspaceClient connection,
    MobileLocalBranchCatalog catalog,
    MobileProjectBranchFavoritesClient client,
    int generation,
  ) async {
    bool current() =>
        _current(connection) &&
        generation == _loadGeneration &&
        identical(_catalog, catalog) &&
        _fresh;
    try {
      final favorites = await client.loadProjectGitFavorites(catalog.projectId);
      if (current()) setState(() => _favorites = favorites);
    } on Object {
      if (current()) {
        setState(() {
          _favoritesOnly = false;
          _favoriteNotice =
              'Could not load shared favorites. Refresh to retry.';
        });
      }
    }
  }

  /// Shows what another app or an Agent changed. After an error the user
  /// refreshes, so that the message stays readable.
  void _followFavorites(MobileWorkspaceClient connection) {
    if (identical(_followed, connection)) return;
    unawaited(_favoriteChanges?.cancel());
    _followed = connection;
    _favoriteChanges = connection.events.listen((event) {
      final catalog = _catalog;
      final client = _favoriteClient(connection);
      if (event.name != 'gitFavoritesChanged' ||
          !_fresh ||
          _favoriteNotice != null ||
          catalog == null ||
          client == null ||
          !_current(connection)) {
        return;
      }
      unawaited(_loadFavorites(connection, catalog, client, _loadGeneration));
    });
  }

  Future<void> _toggleFavorite(MobileLocalBranch source) async {
    final connection = _connection;
    final catalog = _catalog;
    final expected = _favorites;
    if (_busy ||
        connection == null ||
        catalog == null ||
        expected == null ||
        !_current(connection) ||
        catalog.find(source.name, remote: source.remote)?.matches(source) !=
            true) {
      return;
    }
    final client = _favoriteClient(connection);
    if (client == null) return;
    final next = [...expected.branches];
    if (!next.remove(source.name)) next.add(source.name);
    if (next.length > 80) {
      setState(
        () => _favoriteNotice = 'The Host supports up to 80 favorite branches.',
      );
      return;
    }
    setState(() {
      _favoriteBusy = true;
      _favoriteNotice = null;
    });
    try {
      final result = await client.compareAndSetProjectGitFavorites(
        projectId: catalog.projectId,
        expected: expected,
        value: next,
      );
      if (!_current(connection) || !identical(_catalog, catalog)) return;
      if (result.scopeKey != expected.scopeKey ||
          result.branches.length != next.length ||
          !result.branches.toSet().containsAll(next)) {
        throw StateError('Unconfirmed favorites');
      }
      setState(() => _favorites = result);
    } on Object {
      if (_current(connection)) {
        setState(() {
          _favorites = null;
          _favoritesOnly = false;
          _favoriteNotice =
              'Favorite change not confirmed. Refresh before retrying.';
        });
      }
    } finally {
      if (mounted) setState(() => _favoriteBusy = false);
    }
  }

  Future<void> _copy(MobileLocalBranch source, {bool commitId = false}) async {
    final connection = _connection;
    if (_busy ||
        connection == null ||
        !_current(connection) ||
        _catalog?.find(source.name, remote: source.remote)?.matches(source) !=
            true) {
      return;
    }
    try {
      await Clipboard.setData(
        ClipboardData(text: commitId ? source.oid : source.name),
      );
      if (mounted) {
        setState(
          () => _notice = commitId
              ? const MobileText('Commit ID copied')
              : const MobileText('Branch name copied'),
        );
      }
    } on Object {
      if (mounted) {
        setState(
          () => _notice = commitId
              ? const MobileText('Could not copy commit ID')
              : const MobileText('Could not copy branch name'),
        );
      }
    }
  }

  Future<void> _integrate(
    MobileLocalBranch source,
    MobileGitIntegrationAction action,
  ) async {
    final connection = _connection;
    if (_busy ||
        connection is! MobileRuntimeClient ||
        !connection.supportsWorkspaceGitIntegrate ||
        !_current(connection) ||
        _catalog?.find(source.name, remote: source.remote)?.matches(source) !=
            true) {
      return;
    }
    await Navigator.of(context).push<void>(
      MaterialPageRoute(
        builder: (_) => WorkspaceGitIntegrationScreen(
          hostId: widget.hostId,
          workspaceId: widget.workspaceId,
          target: MobileGitIntegrationTarget(
            action: action,
            oid: source.oid,
            label: source.name,
            branchName: source.name,
            remote: source.remote,
          ),
        ),
      ),
    );
    if (mounted) await _reload();
  }

  bool _canOpenWorktree(
    MobileWorkspaceClient? connection,
    MobileLocalBranch item,
  ) =>
      connection is MobileWorkspaceGitBranchWorktreeClient &&
      !item.remote &&
      item.workspaceId != null &&
      item.workspaceId != widget.workspaceId;

  Future<void> _openWorktree(MobileLocalBranch item) async {
    final connection = _connection;
    final observed = _catalog;
    if (_busy ||
        observed == null ||
        connection == null ||
        !_current(connection) ||
        !_canOpenWorktree(connection, item) ||
        observed.find(item.name)?.matches(item) != true) {
      return;
    }
    setState(() {
      _reviewing = true;
      _notice = null;
    });
    try {
      final destination =
          await (connection as MobileWorkspaceGitBranchWorktreeClient)
              .resolveWorkspaceGitBranchWorktree(observed, item);
      if (!mounted) return;
      if (!_current(connection) ||
          !identical(_catalog, observed) ||
          destination.id != item.workspaceId ||
          destination.projectId != observed.projectId ||
          destination.branch != item.name ||
          destination.isArchived ||
          destination.status != 'active' ||
          ModalRoute.of(context)?.isCurrent != true) {
        throw StateError('Worktree changed');
      }
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => WorkspaceTabsScreen(
            hostId: widget.hostId,
            workspace: destination,
          ),
        ),
      );
      if (mounted) await _reload();
    } on Object {
      if (mounted) {
        setState(
          () => _notice = const MobileText(
            'Worktree changed or is unavailable. Refresh branches.',
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _reviewing = false);
    }
  }

  MobileWorkspaceGitBranchCreateWorktreeClient? _newWorktreeClient(
    MobileWorkspaceClient? connection,
  ) {
    if (connection is! MobileWorkspaceGitBranchCreateWorktreeClient) {
      return null;
    }
    final client = connection as MobileWorkspaceGitBranchCreateWorktreeClient;
    return client.supportsWorkspaceGitBranchWorktree ? client : null;
  }

  MobileWorkspaceGitRemoteWorktreeClient? _remoteWorktreeClient(
    MobileWorkspaceClient? connection,
  ) {
    if (connection is! MobileWorkspaceGitRemoteWorktreeClient) return null;
    final client = connection as MobileWorkspaceGitRemoteWorktreeClient;
    return client.supportsWorkspaceGitRemoteWorktree ? client : null;
  }

  Future<void> _createWorktree(MobileLocalBranch item) async {
    final connection = _connection;
    final observed = _catalog;
    final client = item.remote ? null : _newWorktreeClient(connection);
    final remoteClient = item.remote ? _remoteWorktreeClient(connection) : null;
    if (_busy ||
        connection == null ||
        observed == null ||
        !_current(connection) ||
        (item.remote
            ? remoteClient == null || !observed.canOpenRemoteWorktree(item)
            : client == null || !observed.canOpenNewWorktree(item))) {
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _reviewing = true;
      _notice = null;
    });
    var requested = false;
    try {
      String? localName;
      if (item.remote) {
        localName = await Navigator.of(context).push<String>(
          MaterialPageRoute(
            builder: (_) => _BranchNameScreen(
              catalog: observed,
              source: item,
              action: MobileLocalBranchAction.track,
              openWorktree: true,
            ),
          ),
        );
        if (localName == null ||
            !observed.permitsRemoteWorktree(item, localName)) {
          return;
        }
        if (!mounted ||
            !_current(connection) ||
            !identical(_catalog, observed) ||
            ModalRoute.of(context)?.isCurrent != true) {
          return;
        }
      }
      final confirmed =
          item.remote ||
          (await showDialog<bool>(
                context: context,
                builder: (dialogContext) => AlertDialog(
                  title: const MobileText('Open in new worktree?'),
                  scrollable: true,
                  content: Column(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        mobileText(context, 'Branch: {name}', {
                          'name': item.name,
                        }),
                      ),
                      const SizedBox(height: 8),
                      SelectableText(
                        mobileText(context, 'Commit: {id}', {'id': item.oid}),
                      ),
                      const SizedBox(height: 8),
                      const MobileText(
                        'Create a separate workspace using this existing branch. Your current workspace and terminals stay open. No branch is reset, fetched or pushed.',
                      ),
                    ],
                  ),
                  actions: [
                    TextButton(
                      onPressed: () => Navigator.pop(dialogContext, false),
                      child: const MobileText('Cancel'),
                    ),
                    FilledButton(
                      onPressed: () => Navigator.pop(dialogContext, true),
                      child: const MobileText('Create worktree'),
                    ),
                  ],
                ),
              ) ==
              true);
      if (!confirmed ||
          !mounted ||
          !_current(connection) ||
          !identical(_catalog, observed) ||
          ModalRoute.of(context)?.isCurrent != true) {
        return;
      }
      setState(() {
        _reviewing = false;
        _mutating = true;
      });
      requested = true;
      final creation = item.remote
          ? await remoteClient!.createWorkspaceGitRemoteWorktree(
              observed,
              item,
              localName!,
            )
          : await client!.createWorkspaceGitBranchWorktree(observed, item);
      if (!_current(connection) ||
          !identical(_catalog, observed) ||
          !(item.remote
              ? observed.matchesRemoteWorktree(
                  item,
                  localName!,
                  creation.workspace,
                )
              : observed.matchesNewWorktree(item, creation.workspace))) {
        throw StateError('Worktree creation not confirmed');
      }
      if (!mounted) return;
      ref.invalidate(workspaceListControllerProvider(widget.hostId));
      var setup = creation;
      if (creation.hasDeferredSetup) {
        final terminal = await ref.read(
          terminalClientProvider(widget.hostId).future,
        );
        if (!mounted ||
            !_current(connection) ||
            !identical(terminal, connection)) {
          return;
        }
        setup = await launchDeferredWorkspaceSetup(terminal, creation);
      }
      if (!mounted ||
          !_current(connection) ||
          ModalRoute.of(context)?.isCurrent != true) {
        return;
      }
      if (setup.hasSetupWarnings) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText('Worktree created with setup warnings.'),
          ),
        );
      }
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => WorkspaceTabsScreen(
            hostId: widget.hostId,
            workspace: creation.workspace,
          ),
        ),
      );
      if (mounted) await _reload();
    } on Object {
      if (mounted) {
        setState(() {
          if (requested) _catalog = null;
          _notice = const MobileText(
            'Worktree creation not confirmed. Refresh before retrying.',
          );
        });
      }
    } finally {
      if (mounted) {
        if (requested) {
          ref.invalidate(workspaceListControllerProvider(widget.hostId));
        }
        setState(() {
          _reviewing = false;
          _mutating = false;
        });
      }
    }
  }

  bool _canArchive(MobileWorkspaceClient? connection) =>
      connection is MobileRuntimeClient &&
      connection.supportsWorkspaceGitIntegrate &&
      connection.supportsWorkspaceGitArchive;

  Future<void> _archiveBranch(MobileLocalBranch source) async {
    final observed = _catalog;
    final connection = _connection;
    if (_busy ||
        observed == null ||
        connection == null ||
        !_current(connection) ||
        !_canArchive(connection) ||
        observed.find(source.name, remote: source.remote)?.matches(source) !=
            true) {
      return;
    }
    setState(() {
      _reviewing = true;
      _notice = null;
    });
    try {
      final fresh = await (connection as MobileWorkspaceGitBranchManageClient)
          .loadWorkspaceGitBranches(widget.workspaceId);
      if (!mounted) return;
      if (!_current(connection) ||
          !identical(_catalog, observed) ||
          !observed.sameHead(fresh) ||
          fresh.find(source.name, remote: source.remote)?.oid != source.oid ||
          ModalRoute.of(context)?.isCurrent != true) {
        throw StateError('Branch changed');
      }
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => WorkspaceGitArchiveScreen(
            hostId: widget.hostId,
            workspaceId: widget.workspaceId,
            targetOid: source.oid,
            targetLabel: source.name,
          ),
        ),
      );
    } on Object {
      if (mounted) {
        setState(
          () => _notice = const MobileText(
            'Branch changed or could not be verified. Refresh branches.',
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _reviewing = false);
    }
  }

  MobileWorkspaceGitBranchRemoteClient? _remoteClient(
    MobileWorkspaceClient? connection,
    MobileLocalBranchCatalog? catalog,
  ) {
    if (catalog?.remoteActions != true ||
        connection is! MobileWorkspaceGitBranchRemoteClient) {
      return null;
    }
    final client = connection as MobileWorkspaceGitBranchRemoteClient;
    return client.supportsWorkspaceGitBranchRemote ? client : null;
  }

  MobileWorkspaceGitRemoteCheckoutClient? _checkoutClient(
    MobileWorkspaceClient? connection,
  ) {
    if (connection is! MobileWorkspaceGitRemoteCheckoutClient) return null;
    final client = connection as MobileWorkspaceGitRemoteCheckoutClient;
    return client.supportsWorkspaceGitRemoteCheckout ? client : null;
  }

  Future<void> _checkoutRemote(MobileLocalBranch source) async {
    final connection = _connection;
    final observed = _catalog;
    final client = _checkoutClient(connection);
    if (_busy ||
        connection == null ||
        observed == null ||
        client == null ||
        !_current(connection) ||
        !MobileGitRemoteCheckoutReview.permits(observed, source)) {
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _reviewing = true;
      _notice = null;
    });
    try {
      final review = await client.reviewWorkspaceGitRemoteCheckout(
        observed,
        source,
      );
      MobileGitRemoteCheckoutReview.fromJson(review.plan, observed, source);
      if (!mounted ||
          !_current(connection) ||
          !identical(_catalog, observed) ||
          ModalRoute.of(context)?.isCurrent != true) {
        return;
      }
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (dialogContext) => AlertDialog(
          title: const MobileText('Checkout remote branch?'),
          scrollable: true,
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                mobileText(context, 'Remote: {name}', {
                  'name': review.sourceBranch,
                }),
              ),
              Text(
                mobileText(context, 'New local branch: {name}', {
                  'name': review.localBranch,
                }),
              ),
              const SizedBox(height: 8),
              SelectableText(
                mobileText(context, 'Commit: {id}', {'id': review.sourceOid}),
              ),
              const SizedBox(height: 8),
              Text(
                mobileText(context, 'Switch from {branch} in this worktree.', {
                  'branch': review.previousBranch,
                }),
              ),
              const SizedBox(height: 8),
              const MobileText(
                'Create a tracking branch at the locally known commit. Requires a clean working tree. Existing branches are not reset; terminals stay open. No fetch or push.',
              ),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(dialogContext, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(dialogContext, true),
              child: const MobileText('Checkout'),
            ),
          ],
        ),
      );
      if (!mounted ||
          confirmed != true ||
          !_current(connection) ||
          !identical(_catalog, observed) ||
          ModalRoute.of(context)?.isCurrent != true) {
        return;
      }
      setState(() {
        _reviewing = false;
        _mutating = true;
      });
      final cache = ref.read(mobileWorkspaceBrowseCacheProvider);
      try {
        final result = await client.checkoutWorkspaceGitRemoteBranch(
          observed,
          source,
          review,
        );
        if (!mounted ||
            !_current(connection) ||
            result.id != observed.workspaceId ||
            result.projectId != observed.projectId ||
            result.branch != review.localBranch ||
            result.isArchived ||
            result.status != 'active') {
          throw StateError('Checkout not confirmed');
        }
      } finally {
        cache.invalidateWorkspace(widget.hostId, widget.workspaceId);
        if (mounted) {
          ref.invalidate(workspaceListControllerProvider(widget.hostId));
        }
      }
      await _reload();
      if (!mounted) return;
      final fresh = _catalog;
      if (fresh == null ||
          fresh.instanceId != observed.instanceId ||
          fresh.projectId != observed.projectId ||
          fresh.branch != review.localBranch ||
          fresh.headOid != review.sourceOid ||
          fresh.find(review.localBranch)?.upstream != review.sourceBranch) {
        throw StateError('Checkout state changed');
      }
      setState(() {
        _remote = false;
        _filter = MobileGitBranchFilter.all;
        _query.text = review.localBranch;
        _notice = MobileText(
          'Checked out {local} tracking {remote}.',
          values: {'local': review.localBranch, 'remote': review.sourceBranch},
        );
      });
    } on Object {
      if (mounted) {
        setState(() {
          if (_mutating) {
            _catalog = null;
            _connection = null;
          }
          _notice = _mutating
              ? const MobileText(
                  'Checkout not confirmed. Refresh Git and workspace state before retrying.',
                )
              : const MobileText(
                  'Remote checkout unavailable. Check for local branch conflicts, uncommitted changes, and upstream configuration.',
                );
        });
      }
    } finally {
      if (mounted) {
        setState(() {
          _reviewing = false;
          _mutating = false;
        });
      }
    }
  }

  Future<void> _reviewRemote(
    MobileLocalBranch source,
    MobileGitBranchRemoteAction action, {
    MobileLocalBranch? selectedUpstream,
  }) async {
    final connection = _connection;
    final observed = _catalog;
    final client = _remoteClient(connection, observed);
    if (_busy ||
        connection == null ||
        observed == null ||
        client == null ||
        !_current(connection) ||
        observed.operationInProgress ||
        observed.find(source.name, remote: source.remote)?.matches(source) !=
            true) {
      return;
    }
    if (selectedUpstream != null &&
        (action != MobileGitBranchRemoteAction.pull ||
            observed
                    .currentUpstreamPullSource(selectedUpstream)
                    ?.matches(source) !=
                true)) {
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _reviewing = true;
      _notice = null;
    });
    final label = selectedUpstream != null
        ? 'Pull into Current Branch'
        : switch (action) {
            MobileGitBranchRemoteAction.pull => 'Pull branch',
            MobileGitBranchRemoteAction.push => 'Push branch',
            MobileGitBranchRemoteAction.deleteRemote => 'Delete remote branch',
          };
    try {
      final review = await client.reviewWorkspaceGitBranchRemote(
        observed,
        source,
        action,
      );
      if (selectedUpstream != null) {
        review.verifyCurrentUpstreamPull(observed, selectedUpstream);
      }
      if (!mounted) return;
      if (!_current(connection) ||
          !identical(_catalog, observed) ||
          ModalRoute.of(context)?.isCurrent != true) {
        throw StateError('Branch changed');
      }
      String detail(BuildContext context) => selectedUpstream != null
          ? mobileText(
              context,
              'Fetch the latest tip of {upstream} and fast-forward the current worktree ({branch}). The remote tip may be newer than the cached branch list. The upstream stays unchanged; local changes and divergent history are rejected.',
              {'upstream': selectedUpstream.name, 'branch': source.name},
            )
          : switch (action) {
              MobileGitBranchRemoteAction.pull =>
                review.targetWorkspaceName == null
                    ? mobileText(
                        context,
                        'Fetch and fast-forward only the selected local branch. No checkout or changes to the current worktree.',
                      )
                    : mobileText(
                        context,
                        'Fetch and fast-forward the selected worktree: {name}. Local changes and divergent history are rejected.',
                        {'name': review.targetWorkspaceName},
                      ),
              MobileGitBranchRemoteAction.push =>
                review.publish
                    ? mobileText(
                        context,
                        'Publish the reviewed commit and set its upstream. No checkout or force push.',
                      )
                    : mobileText(
                        context,
                        'Push the reviewed commit to its upstream. No checkout or force push.',
                      ),
              MobileGitBranchRemoteAction.deleteRemote => mobileText(
                context,
                'Permanently remove the reviewed remote branch. Local branches are preserved. The Host refuses deletion if the remote tip has changed.',
              ),
            };
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (dialogContext) => AlertDialog(
          title: Text(
            mobileText(dialogContext, '{action}?', {
              'action': mobileText(dialogContext, label),
            }),
          ),
          scrollable: true,
          content: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                source.name,
                style: Theme.of(dialogContext).textTheme.titleMedium,
              ),
              const SizedBox(height: 8),
              Text(
                mobileText(dialogContext, 'Remote: {name}', {
                  'name': review.remote,
                }),
              ),
              Text(
                mobileText(dialogContext, 'Remote branch: {name}', {
                  'name': review.remoteBranch,
                }),
              ),
              const SizedBox(height: 8),
              SelectableText(
                selectedUpstream == null
                    ? mobileText(dialogContext, 'Commit: {id}', {
                        'id': review.sourceOid,
                      })
                    : mobileText(dialogContext, 'Current HEAD: {id}', {
                        'id': review.sourceOid,
                      }),
              ),
              const SizedBox(height: 12),
              Text(detail(dialogContext)),
            ],
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(dialogContext, false),
              child: const MobileText('Cancel'),
            ),
            FilledButton(
              style: action == MobileGitBranchRemoteAction.deleteRemote
                  ? FilledButton.styleFrom(
                      backgroundColor: Theme.of(dialogContext)
                          .colorScheme
                          .error,
                      foregroundColor: Theme.of(dialogContext)
                          .colorScheme
                          .onError,
                    )
                  : null,
              onPressed: () => Navigator.pop(dialogContext, true),
              child: MobileText(label),
            ),
          ],
        ),
      );
      if (!mounted || confirmed != true) return;
      if (!_current(connection) || !identical(_catalog, observed)) {
        throw StateError('Branch changed');
      }
      setState(() {
        _reviewing = false;
        _mutating = true;
      });
      if (selectedUpstream != null) {
        final fresh = await (connection as MobileWorkspaceGitBranchManageClient)
            .loadWorkspaceGitBranches(widget.workspaceId);
        final upstream = fresh.find(selectedUpstream.name, remote: true);
        // The cached upstream SHA may advance; the confirmed operation fetches
        // its latest tip. The local HEAD, upstream mapping and worktree may not.
        if (!_current(connection) ||
            !observed.sameHead(fresh) ||
            upstream == null ||
            fresh.currentUpstreamPullSource(upstream)?.matches(source) !=
                true) {
          throw StateError('Current branch or upstream changed');
        }
        review.verifyCurrentUpstreamPull(fresh, upstream);
      }
      final cache = selectedUpstream == null
          ? null
          : ref.read(mobileWorkspaceBrowseCacheProvider);
      String? result;
      try {
        result = await client.applyWorkspaceGitBranchRemote(
          observed,
          source,
          action,
          review,
        );
      } finally {
        cache?.invalidateWorkspace(widget.hostId, widget.workspaceId);
      }
      if (!mounted) return;
      if (!_current(connection)) throw StateError('Connection changed');
      await _reload();
      if (!mounted) return;
      if (selectedUpstream != null) {
        final fresh = _catalog;
        if (!_current(connection) ||
            fresh == null ||
            fresh.workspaceId != observed.workspaceId ||
            fresh.projectId != observed.projectId ||
            fresh.instanceId != observed.instanceId ||
            fresh.branch != observed.branch ||
            result == null ||
            fresh.headOid != result ||
            fresh.find(fresh.branch)?.workspaceId != observed.workspaceId ||
            fresh.find(fresh.branch)?.upstream != selectedUpstream.name) {
          throw StateError('Current pull not confirmed');
        }
      }
      setState(
        () => _notice = selectedUpstream != null
            ? MobileText(
                'Pulled {upstream} into {branch} · {id}.',
                values: {
                  'upstream': selectedUpstream.name,
                  'branch': source.name,
                  'id': result!.substring(0, 12),
                },
              )
            : switch (action) {
                MobileGitBranchRemoteAction.pull => MobileText(
                  'Pulled {branch} · {id}.',
                  values: {
                    'branch': source.name,
                    'id': result!.substring(0, 12),
                  },
                ),
                MobileGitBranchRemoteAction.push => MobileText(
                  'Pushed {branch} to {remote}/{target}.',
                  values: {
                    'branch': source.name,
                    'remote': review.remote,
                    'target': review.remoteBranch,
                  },
                ),
                MobileGitBranchRemoteAction.deleteRemote => MobileText(
                  'Deleted remote branch {name}.',
                  values: {'name': source.name},
                ),
              },
      );
    } on Object {
      if (mounted) {
        setState(() {
          if (_mutating) {
            _catalog = null;
            _connection = null;
          }
          _notice = _mutating
              ? const MobileText(
                  'Remote branch operation not confirmed. Refresh and review before retrying.',
                )
              : const MobileText(
                  'Branch remote operation unavailable. Check the upstream, worktree and branch state, then refresh.',
                );
        });
      }
    } finally {
      if (mounted) {
        setState(() {
          _reviewing = false;
          _mutating = false;
        });
      }
    }
  }

  bool _canBrowseHistory(MobileWorkspaceClient? connection) =>
      connection is MobileRuntimeClient &&
      connection.supportsWorkspaceGitHistory &&
      connection.supportsWorkspaceGitBranchHistory &&
      connection.supportsWorkspaceGitHistoryPaging;

  bool _canCompare(MobileWorkspaceClient? connection) =>
      connection is MobileRuntimeClient &&
      connection.supportsWorkspaceGitBranchHistory &&
      connection.supportsWorkspaceGitCompare;

  Future<void> _browse(
    MobileLocalBranch source, {
    required bool history,
  }) async {
    final observed = _catalog;
    final connection = _connection;
    if (_busy ||
        observed == null ||
        connection == null ||
        !_current(connection) ||
        connection is! MobileWorkspaceGitBranchManageClient ||
        observed.find(source.name, remote: source.remote)?.matches(source) !=
            true ||
        (history
            ? !_canBrowseHistory(connection)
            : !_canCompare(connection) || source.oid == observed.headOid)) {
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() {
      _reviewing = true;
      _notice = null;
    });
    try {
      final fresh = await (connection as MobileWorkspaceGitBranchManageClient)
          .loadWorkspaceGitBranches(widget.workspaceId);
      if (!mounted) return;
      if (!_current(connection) ||
          !identical(_catalog, observed) ||
          !observed.sameHead(fresh) ||
          fresh.find(source.name, remote: source.remote)?.oid != source.oid ||
          ModalRoute.of(context)?.isCurrent != true) {
        throw StateError('Branch changed');
      }
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => history
              ? WorkspaceGitHistoryScreen(
                  hostId: widget.hostId,
                  workspaceId: widget.workspaceId,
                  workspaceName: widget.workspaceName ?? widget.workspaceId,
                  initialScope: MobileGitBranchScope.all,
                  initialBranch: MobileGitSelectedBranch(
                    name: source.name,
                    remote: source.remote,
                  ),
                )
              : WorkspaceGitCompareScreen(
                  hostId: widget.hostId,
                  workspaceId: widget.workspaceId,
                  baseCommit: fresh.headOid,
                  targetCommit: source.oid,
                  includeBranches: true,
                ),
        ),
      );
      if (mounted &&
          history &&
          connection is MobileRuntimeClient &&
          connection.supportsWorkspaceGitIntegrate) {
        await _reload();
      }
    } on Object {
      if (mounted) {
        setState(() {
          _notice = const MobileText(
            'Branch selection changed or could not be verified. Refresh branches.',
          );
        });
      }
    } finally {
      if (mounted) setState(() => _reviewing = false);
    }
  }

  bool _canName(
    MobileLocalBranchCatalog catalog,
    MobileLocalBranch source,
    MobileLocalBranchAction action,
  ) =>
      catalog.canMutate &&
      validMobileLocalBranchName(source.name) &&
      (source.remote
          ? action == MobileLocalBranchAction.track &&
                !catalog.remoteTruncated &&
                catalog.items.length < mobileBranchCatalogLimit
          : action == MobileLocalBranchAction.create
          ? catalog.items.length < mobileBranchCatalogLimit
          : action == MobileLocalBranchAction.rename &&
                !source.protected &&
                source.name != catalog.branch &&
                source.name != 'main' &&
                source.name != 'master');

  Future<void> _review(
    MobileLocalBranch source,
    MobileLocalBranchAction action,
  ) async {
    final observed = _catalog;
    final connection = _connection;
    if (_busy ||
        observed == null ||
        connection == null ||
        !_current(connection) ||
        connection is! MobileWorkspaceGitBranchManageClient ||
        !(connection as MobileWorkspaceGitBranchManageClient)
            .supportsWorkspaceGitBranchManage ||
        observed.find(source.name, remote: source.remote)?.matches(source) !=
            true ||
        (action == MobileLocalBranchAction.delete
            ? !observed.permits(action, source)
            : !_canName(observed, source, action))) {
      return;
    }
    final client = connection as MobileWorkspaceGitBranchManageClient;
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() => _reviewing = true);
    try {
      String? newName;
      if (action == MobileLocalBranchAction.delete) {
        final confirmed = await showDialog<bool>(
          context: context,
          builder: (context) => AlertDialog(
            title: const MobileText('Delete merged branch?'),
            scrollable: true,
            content: Text(
              mobileText(
                context,
                'Remove the local branch "{name}" at {oid} only if its commits are reachable from {branch} ({head}). No force delete, remote deletion, or worktree changes.',
                {
                  'name': source.name,
                  'oid': source.oid,
                  'branch': observed.branch,
                  'head': observed.headOid.substring(0, 12),
                },
              ),
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context, false),
                child: const MobileText('Cancel'),
              ),
              FilledButton(
                onPressed: () => Navigator.pop(context, true),
                child: const MobileText('Delete branch'),
              ),
            ],
          ),
        );
        if (confirmed != true) return;
      } else {
        newName = await Navigator.of(context).push<String>(
          MaterialPageRoute(
            builder: (_) => _BranchNameScreen(
              catalog: observed,
              source: source,
              action: action,
            ),
          ),
        );
        if (newName == null) return;
      }
      if (!mounted ||
          !_current(connection) ||
          !identical(_catalog, observed) ||
          ModalRoute.of(context)?.isCurrent != true) {
        return;
      }
      setState(() {
        _reviewing = false;
        _mutating = true;
        _notice = null;
      });
      // Fresh exact branch and workspace identity before a mutation. The
      // Host independently repeats these guards under its Git write gate.
      final fresh = await client.loadWorkspaceGitBranches(widget.workspaceId);
      if (!_current(connection) ||
          !observed.sameHead(fresh) ||
          fresh.find(source.name, remote: source.remote)?.matches(source) !=
              true ||
          !fresh.permits(action, source, newBranch: newName)) {
        throw StateError('Branch changed');
      }
      final result = await client.mutateWorkspaceGitBranch(
        fresh,
        action,
        source,
        newBranch: newName,
      );
      if (!_current(connection)) throw StateError('Connection changed');
      if (!fresh.sameHead(result) ||
          result.truncated ||
          result.operationInProgress ||
          (action == MobileLocalBranchAction.track &&
              (result.remoteTruncated ||
                  result.find(newName!)?.upstream != source.name)) ||
          (action == MobileLocalBranchAction.create ||
                  action == MobileLocalBranchAction.track
              ? result.find(source.name, remote: source.remote)?.oid !=
                    source.oid
              : result.find(source.name) != null) ||
          (action != MobileLocalBranchAction.delete &&
              result.find(newName!)?.oid != source.oid)) {
        throw StateError('Branch receipt changed');
      }
      setState(() {
        _catalog = result;
        _notice = switch (action) {
          MobileLocalBranchAction.create => MobileText(
            'Created {name}. Current checkout unchanged.',
            values: {'name': newName},
          ),
          MobileLocalBranchAction.rename => MobileText(
            'Renamed {old} to {name}.',
            values: {'old': source.name, 'name': newName},
          ),
          MobileLocalBranchAction.delete => MobileText(
            'Deleted {name}.',
            values: {'name': source.name},
          ),
          MobileLocalBranchAction.track => MobileText(
            'Created {name} tracking {source}. Current checkout unchanged.',
            values: {'name': newName, 'source': source.name},
          ),
        };
        if (newName != null) {
          _query.text = newName;
          _filter = MobileGitBranchFilter.all;
          _remote = false;
          _favoritesOnly = false;
        }
      });
    } on Object {
      if (mounted) {
        setState(() {
          _catalog = null;
          _connection = null;
          _notice = const MobileText(
            'Branch operation not confirmed. Refresh and review before retrying.',
          );
        });
      }
    } finally {
      if (mounted) {
        setState(() {
          _reviewing = false;
          _mutating = false;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final connection = ref
        .watch(workspaceClientProvider(widget.hostId))
        .asData
        ?.value;
    final matching = connection != null && identical(connection, _connection);
    final catalog = matching && _catalog?.workspaceId == widget.workspaceId
        ? _catalog
        : null;
    final readOnly = switch (_readOnly) {
      (final hostId, final workspaceId, final rows)
          when matching &&
              hostId == widget.hostId &&
              workspaceId == widget.workspaceId =>
        rows,
      _ => null,
    };
    final needle = _query.text.trim().toLowerCase();
    final visibleReadOnly = readOnly
        ?.where(
          (row) =>
              row.name.toLowerCase().contains(needle) ||
              row.oid.contains(needle),
        )
        .toList();
    final favorites = catalog == null ? null : _favorites;
    final remote = _remote && catalog?.remoteItems != null;
    final projection = _projectionCache.project(
      catalog: catalog,
      favorites: favorites,
      remote: remote,
      filter: _filter,
      query: _query.text,
      favoritesOnly: _favoritesOnly,
    );
    final pinned = projection.pinned;
    final visible = projection.visible;
    final current = projection.current;
    final canRemote = _remoteClient(connection, catalog) != null;
    return PopScope(
      canPop: !_mutating,
      child: Scaffold(
        appBar: AppBar(
          title: Text(
            catalog?.remoteItems == null
                ? mobileText(context, 'Local branches')
                : mobileText(context, 'Branches'),
          ),
          actions: [
            IconButton(
              tooltip: mobileText(context, 'Refresh branches'),
              onPressed: _requestBusy ? null : _reload,
              icon: const Icon(Icons.refresh),
            ),
          ],
        ),
        body: SafeArea(
          child: CustomScrollView(
            keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
            slivers: [
              SliverToBoxAdapter(
                child: Padding(
                  padding: const EdgeInsets.all(12),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      if (catalog != null) ...[
                        Text(
                          mobileText(context, 'Current: {branch} · {id}', {
                            'branch': catalog.branch,
                            'id': catalog.headOid.substring(0, 12),
                          }),
                          style: Theme.of(context).textTheme.titleSmall,
                        ),
                        const MobileText(
                          'Local branches shared by all worktrees. Operations apply to the selected branch.',
                        ),
                        if (catalog.remoteItems != null) ...[
                          Wrap(
                            spacing: 6,
                            children: [
                              ChoiceChip(
                                label: const MobileText('Local'),
                                selected: !remote,
                                onSelected: _mutating || _reviewing
                                    ? null
                                    : (_) => setState(() => _remote = false),
                              ),
                              ChoiceChip(
                                label: const MobileText('Remote'),
                                selected: remote,
                                onSelected: _mutating || _reviewing
                                    ? null
                                    : (_) => setState(() => _remote = true),
                              ),
                            ],
                          ),
                          if (remote)
                            const MobileText(
                              'Remote-tracking refs from the last fetch. Creating a local tracking branch does not switch the current worktree.',
                            ),
                        ],
                        const SizedBox(height: 8),
                        if (!remote)
                          FilledButton.icon(
                            onPressed:
                                !_busy &&
                                    current != null &&
                                    _canName(
                                      catalog,
                                      current,
                                      MobileLocalBranchAction.create,
                                    )
                                ? () => _review(
                                    current,
                                    MobileLocalBranchAction.create,
                                  )
                                : null,
                            icon: const Icon(Icons.add),
                            label: const MobileText('New branch from HEAD'),
                          ),
                        const SizedBox(height: 8),
                        TextField(
                          controller: _query,
                          readOnly: _mutating || _reviewing,
                          textInputAction: TextInputAction.search,
                          onChanged: (_) => setState(() {}),
                          decoration: InputDecoration(
                            hintText: remote
                                ? mobileText(
                                    context,
                                    'Find remote branch or commit',
                                  )
                                : mobileText(
                                    context,
                                    'Find local branch or commit',
                                  ),
                            prefixIcon: const Icon(Icons.search),
                            suffixIcon: _query.text.isEmpty
                                ? null
                                : IconButton(
                                    tooltip: mobileText(
                                      context,
                                      'Clear branch filter',
                                    ),
                                    onPressed: _mutating || _reviewing
                                        ? null
                                        : () => setState(_query.clear),
                                    icon: const Icon(Icons.clear),
                                  ),
                          ),
                        ),
                        Row(
                          spacing: 8,
                          children: [
                            if (!remote)
                              Expanded(
                                child: AleraDropdownField(
                                  key: const ValueKey('git-branch-filter'),
                                  value: _filter,
                                  enabled: !_mutating && !_reviewing,
                                  tapHeight: AleraTokens.minTapTarget,
                                  entries: [
                                    for (final filter
                                        in MobileGitBranchFilter.values)
                                      AleraDropdownFieldEntry(
                                        value: filter,
                                        label: mobileText(
                                          context,
                                          switch (filter) {
                                            MobileGitBranchFilter.all =>
                                              'All Branches',
                                            MobileGitBranchFilter.available =>
                                              'Unused',
                                            MobileGitBranchFilter.merged =>
                                              'Merged',
                                          },
                                        ),
                                      ),
                                  ],
                                  onChanged: (filter) =>
                                      setState(() => _filter = filter),
                                ),
                              ),
                            if (favorites != null)
                              FilterChip(
                                label: const MobileText('Favorites'),
                                selected: _favoritesOnly,
                                onSelected: _busy
                                    ? null
                                    : (value) => setState(
                                        () => _favoritesOnly = value,
                                      ),
                              ),
                          ],
                        ),
                        Text(
                          mobileText(context, '{count} of {total} branches', {
                            'count': visible.length,
                            'total': projection.allCount,
                          }),
                        ),
                        if (!_fresh)
                          Text(
                            _loading
                                ? mobileText(
                                    context,
                                    'Showing previous branches · Updating…',
                                  )
                                : mobileText(
                                    context,
                                    'Previous branch snapshot · Refresh to enable actions.',
                                  ),
                          ),
                        if (remote
                            ? catalog.remoteTruncated
                            : catalog.truncated)
                          const MobileText(
                            'Showing up to 512 branches. Refresh from the Host; editing requires a complete catalog.',
                          ),
                        if (catalog.operationInProgress)
                          const MobileText(
                            'Finish the current Git operation before changing branches.',
                          ),
                      ],
                      if (readOnly != null) ...[
                        const MobileText('Local branches · Read-only'),
                        TextField(
                          controller: _query,
                          onChanged: (_) => setState(() {}),
                          decoration: InputDecoration(
                            hintText: mobileText(
                              context,
                              'Find local branch or commit',
                            ),
                            prefixIcon: const Icon(Icons.search),
                          ),
                        ),
                      ],
                      if ((_catalog != null || _readOnly != null) &&
                          catalog == null &&
                          readOnly == null)
                        const MobileText(
                          'Host connection changed. Refresh branches.',
                        ),
                      if (_notice != null)
                        Padding(
                          padding: const EdgeInsets.only(top: 8),
                          child: _notice!,
                        ),
                      if (_favoriteNotice != null)
                        Padding(
                          padding: const EdgeInsets.only(top: 8),
                          child: MobileText(_favoriteNotice!),
                        ),
                      if (_loading || _mutating || _favoriteBusy)
                        const LinearProgressIndicator(),
                    ],
                  ),
                ),
              ),
              if (visibleReadOnly != null && visibleReadOnly.isNotEmpty)
                SliverList.builder(
                  itemCount: visibleReadOnly.length,
                  itemBuilder: (context, index) {
                    final row = visibleReadOnly[index];
                    return ListTile(
                      key: ValueKey('read-only-local-branch-${row.name}'),
                      leading: const Icon(Icons.account_tree_outlined),
                      title: Text(
                        row.name,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                      subtitle: Text(row.oid.substring(0, 12)),
                    );
                  },
                )
              else if (catalog == null || visible.isEmpty)
                SliverToBoxAdapter(
                  child: Padding(
                    padding: const EdgeInsets.all(16),
                    child: Center(
                      child: Text(
                        _loading
                            ? mobileText(context, 'Loading branches…')
                            : readOnly != null
                            ? mobileText(context, 'No matching local branches')
                            : catalog == null
                            ? mobileText(context, 'Refresh branch list')
                            : remote
                            ? mobileText(context, 'No matching remote branches')
                            : mobileText(context, 'No matching local branches'),
                      ),
                    ),
                  ),
                )
              else
                SliverList.builder(
                  itemCount: visible.length,
                  itemBuilder: (context, index) {
                    final item = visible[index];
                    final selected =
                        !item.remote && item.name == catalog.branch;
                    final favorite = pinned.contains(item.name);
                    return ListTile(
                      key: ValueKey(
                        '${item.remote ? 'remote' : 'local'}-branch-${item.name}',
                      ),
                      leading: Icon(
                        item.remote
                            ? Icons.cloud_outlined
                            : selected
                            ? Icons.check_circle_outline
                            : Icons.account_tree_outlined,
                      ),
                      title: Text(
                        item.name,
                        maxLines: 3,
                        overflow: TextOverflow.ellipsis,
                      ),
                      subtitle: Text(
                        [
                          item.oid.substring(0, 12),
                          if (item.remote)
                            mobileText(context, 'Remote tracking ref'),
                          if (selected)
                            mobileText(context, 'Current')
                          else if (item.protected && !item.remote)
                            mobileText(context, 'In use / protected'),
                          if (item.workspaceName != null && !selected)
                            mobileText(context, 'Worktree: {name}', {
                              'name': item.workspaceName,
                            }),
                          if (item.upstream != null)
                            mobileText(context, 'Tracks {name}', {
                              'name': item.upstream,
                            }),
                          if (item.merged)
                            mobileText(context, 'Merged into HEAD')
                          else
                            mobileText(context, 'Unmerged'),
                        ].join(' · '),
                      ),
                      onTap: !_busy && _canOpenWorktree(connection, item)
                          ? () => _openWorktree(item)
                          : null,
                      trailing: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          if (favorites != null)
                            IconButton(
                              tooltip: favorite
                                  ? mobileText(
                                      context,
                                      'Remove favorite {branch}',
                                      {'branch': item.name},
                                    )
                                  : mobileText(context, 'Favorite {branch}', {
                                      'branch': item.name,
                                    }),
                              icon: Icon(
                                favorite ? Icons.star : Icons.star_border,
                              ),
                              onPressed: _busy
                                  ? null
                                  : () => _toggleFavorite(item),
                            ),
                          PopupMenuButton<String>(
                            tooltip: item.remote
                                ? mobileText(
                                    context,
                                    'Actions for remote {name}',
                                    {'name': item.name},
                                  )
                                : mobileText(context, 'Actions for {name}', {
                                    'name': item.name,
                                  }),
                            enabled: !_busy,
                            onSelected: (value) {
                              if (value == 'copy') {
                                unawaited(_copy(item));
                              } else if (value == 'copyCommit') {
                                unawaited(_copy(item, commitId: true));
                              } else if (value == 'worktree') {
                                unawaited(_openWorktree(item));
                              } else if (value == 'newWorktree') {
                                unawaited(_createWorktree(item));
                              } else if (value == 'archive') {
                                unawaited(_archiveBranch(item));
                              } else if (value == 'checkoutRemote') {
                                unawaited(_checkoutRemote(item));
                              } else if (value == 'pullCurrent') {
                                final source = catalog
                                    .currentUpstreamPullSource(item);
                                if (source != null) {
                                  unawaited(
                                    _reviewRemote(
                                      source,
                                      MobileGitBranchRemoteAction.pull,
                                      selectedUpstream: item,
                                    ),
                                  );
                                }
                              } else if (value == 'pullRemote' ||
                                  value == 'pushRemote' ||
                                  value == 'deleteRemote') {
                                unawaited(
                                  _reviewRemote(item, switch (value) {
                                    'pullRemote' =>
                                      MobileGitBranchRemoteAction.pull,
                                    'pushRemote' =>
                                      MobileGitBranchRemoteAction.push,
                                    _ =>
                                      MobileGitBranchRemoteAction.deleteRemote,
                                  }),
                                );
                              } else if (value == 'merge' ||
                                  value == 'rebase') {
                                unawaited(
                                  _integrate(
                                    item,
                                    value == 'merge'
                                        ? MobileGitIntegrationAction.merge
                                        : MobileGitIntegrationAction.rebase,
                                  ),
                                );
                              } else if (value == 'history' ||
                                  value == 'compare') {
                                unawaited(
                                  _browse(item, history: value == 'history'),
                                );
                              } else {
                                unawaited(
                                  _review(
                                    item,
                                    MobileLocalBranchAction.values.byName(
                                      value,
                                    ),
                                  ),
                                );
                              }
                            },
                            itemBuilder: (_) => [
                              if (item.remote &&
                                  _checkoutClient(connection) != null)
                                PopupMenuItem(
                                  value: 'checkoutRemote',
                                  enabled:
                                      MobileGitRemoteCheckoutReview.permits(
                                        catalog,
                                        item,
                                      ),
                                  child: const MobileText(
                                    'Checkout Remote Branch',
                                  ),
                                ),
                              if (_canOpenWorktree(connection, item))
                                const PopupMenuItem(
                                  value: 'worktree',
                                  child: MobileText('Open existing worktree'),
                                ),
                              if (item.remote
                                  ? _remoteWorktreeClient(connection) != null &&
                                        catalog.canOpenRemoteWorktree(item)
                                  : _newWorktreeClient(connection) != null &&
                                        catalog.canOpenNewWorktree(item))
                                const PopupMenuItem(
                                  value: 'newWorktree',
                                  child: MobileText('Open in new worktree'),
                                ),
                              if (_canArchive(connection))
                                const PopupMenuItem(
                                  value: 'archive',
                                  child: MobileText('Export branch archive'),
                                ),
                              if (canRemote &&
                                  !catalog.operationInProgress) ...[
                                if (!item.remote)
                                  const PopupMenuItem(
                                    value: 'pullRemote',
                                    child: MobileText('Pull branch'),
                                  ),
                                if (!item.remote)
                                  const PopupMenuItem(
                                    value: 'pushRemote',
                                    child: MobileText('Push branch'),
                                  ),
                                if (item.remote)
                                  const PopupMenuItem(
                                    value: 'deleteRemote',
                                    child: MobileText('Delete remote branch'),
                                  ),
                                if (item.remote)
                                  PopupMenuItem(
                                    value: 'pullCurrent',
                                    enabled:
                                        catalog.currentUpstreamPullSource(
                                          item,
                                        ) !=
                                        null,
                                    child: const MobileText(
                                      'Pull into Current Branch',
                                    ),
                                  ),
                              ],
                              if (_canBrowseHistory(connection))
                                const PopupMenuItem(
                                  value: 'history',
                                  child: MobileText('View branch history'),
                                ),
                              if (_canCompare(connection))
                                PopupMenuItem(
                                  value: 'compare',
                                  enabled: item.oid != catalog.headOid,
                                  child: const MobileText(
                                    'Compare with current HEAD',
                                  ),
                                ),
                              if (connection is MobileRuntimeClient &&
                                  connection.supportsWorkspaceGitIntegrate &&
                                  !selected &&
                                  !catalog.operationInProgress) ...[
                                const PopupMenuItem(
                                  value: 'merge',
                                  child: MobileText(
                                    'Merge into current branch',
                                  ),
                                ),
                                const PopupMenuItem(
                                  value: 'rebase',
                                  child: MobileText(
                                    'Rebase current branch onto this',
                                  ),
                                ),
                              ],
                              const PopupMenuItem(
                                value: 'copy',
                                child: MobileText('Copy branch name'),
                              ),
                              const PopupMenuItem(
                                value: 'copyCommit',
                                child: MobileText('Copy full commit ID'),
                              ),
                              if (item.remote)
                                PopupMenuItem(
                                  value: 'track',
                                  enabled: _canName(
                                    catalog,
                                    item,
                                    MobileLocalBranchAction.track,
                                  ),
                                  child: const MobileText(
                                    'Create local tracking branch',
                                  ),
                                ),
                              if (!item.remote)
                                PopupMenuItem(
                                  value: 'create',
                                  enabled: _canName(
                                    catalog,
                                    item,
                                    MobileLocalBranchAction.create,
                                  ),
                                  child: const MobileText(
                                    'Create branch from here',
                                  ),
                                ),
                              if (!item.remote)
                                PopupMenuItem(
                                  value: 'rename',
                                  enabled: _canName(
                                    catalog,
                                    item,
                                    MobileLocalBranchAction.rename,
                                  ),
                                  child: const MobileText('Rename branch'),
                                ),
                              if (!item.remote)
                                PopupMenuItem(
                                  value: 'delete',
                                  enabled: catalog.permits(
                                    MobileLocalBranchAction.delete,
                                    item,
                                  ),
                                  child: const MobileText(
                                    'Delete merged branch',
                                  ),
                                ),
                            ],
                          ),
                        ],
                      ),
                    );
                  },
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class _BranchNameScreen extends StatefulWidget {
  const _BranchNameScreen({
    required this.catalog,
    required this.source,
    required this.action,
    this.openWorktree = false,
  });
  final MobileLocalBranchCatalog catalog;
  final MobileLocalBranch source;
  final MobileLocalBranchAction action;
  final bool openWorktree;

  @override
  State<_BranchNameScreen> createState() => _BranchNameScreenState();
}

class _BranchNameScreenState extends State<_BranchNameScreen> {
  late final _name = TextEditingController(
    text: widget.action == MobileLocalBranchAction.rename
        ? widget.source.name
        : widget.action == MobileLocalBranchAction.track
        ? widget.source.name.split('/').skip(1).join('/')
        : '',
  );

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final create = widget.action == MobileLocalBranchAction.create;
    final tracking = widget.action == MobileLocalBranchAction.track;
    final label = widget.openWorktree
        ? mobileText(context, 'Create worktree')
        : tracking
        ? mobileText(context, 'Create tracking branch')
        : create
        ? mobileText(context, 'Create branch')
        : mobileText(context, 'Rename branch');
    final name = _name.text;
    final valid = widget.openWorktree
        ? widget.catalog.permitsRemoteWorktree(widget.source, name)
        : widget.catalog.permits(widget.action, widget.source, newBranch: name);
    final error =
        name.isEmpty ||
            (widget.action == MobileLocalBranchAction.rename &&
                name == widget.source.name)
        ? null
        : !validMobileLocalBranchName(name)
        ? mobileText(context, 'Invalid Git branch name')
        : widget.catalog.find(name) != null
        ? mobileText(context, 'Branch already exists')
        : null;
    return Scaffold(
      appBar: AppBar(title: Text(label)),
      body: SafeArea(
        child: LayoutBuilder(
          builder: (context, constraints) {
            final confirm = FilledButton(
              onPressed: valid ? () => Navigator.pop(context, name) : null,
              child: Text(label),
            );
            final compact = constraints.maxHeight < 180;
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Expanded(
                  child: SingleChildScrollView(
                    padding: const EdgeInsets.all(12),
                    keyboardDismissBehavior:
                        ScrollViewKeyboardDismissBehavior.onDrag,
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        Text(
                          mobileText(context, 'Source: {name}', {
                            'name': widget.source.name,
                          }),
                          style: Theme.of(context).textTheme.titleMedium,
                        ),
                        SelectableText(widget.source.oid),
                        const SizedBox(height: 12),
                        Text(
                          widget.openWorktree
                              ? mobileText(
                                  context,
                                  'Create a separate workspace with a new local tracking branch at this exact cached commit. The current workspace and terminals stay open. No fetch or push.',
                                )
                              : tracking
                              ? mobileText(
                                  context,
                                  'Create a local branch at this exact remote-tracking commit and configure its upstream. The current branch, index and working files stay unchanged.',
                                )
                              : create
                              ? mobileText(
                                  context,
                                  'Create a new local branch at this exact commit. The current branch, index and working files stay unchanged.',
                                )
                              : mobileText(
                                  context,
                                  'Rename the selected unused local branch, retaining its commit and tracking configuration. Existing worktrees are protected.',
                                ),
                        ),
                        const SizedBox(height: 16),
                        TextField(
                          controller: _name,
                          autofocus: true,
                          autocorrect: false,
                          enableSuggestions: false,
                          textCapitalization: TextCapitalization.none,
                          textInputAction: TextInputAction.done,
                          onChanged: (_) => setState(() {}),
                          onSubmitted: (_) =>
                              FocusManager.instance.primaryFocus?.unfocus(),
                          decoration: InputDecoration(
                            labelText: mobileText(context, 'New branch name'),
                            errorText: error,
                            hintText: 'feature/my-change',
                          ),
                        ),
                        if (compact) ...[const SizedBox(height: 12), confirm],
                      ],
                    ),
                  ),
                ),
                if (!compact)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
                    child: confirm,
                  ),
              ],
            );
          },
        ),
      ),
    );
  }
}
