import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/anchored_card.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workspace_branch_actions.dart';
import 'package:alera_web/src/features/workbench/application/workspace_branches.dart';
import 'package:alera_web/src/features/workbench/application/workspace_history.dart';
import 'package:alera_web/src/features/workbench/application/workspace_merge.dart';
import 'package:alera_web/src/features/workbench/presentation/branch_commands.dart';
import 'package:alera_web/src/features/workbench/presentation/branch_list.dart';
import 'package:alera_web/src/features/workbench/presentation/refresh_idle.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The current branch at the right end of the status bar, and a list to switch
/// to another one, as on the desktop.
class const BranchControl({
  super.key,
  required final String runtimeId,
  required final WorkspaceSummary workspace,
  required final ValueChanged<String> onOpenWorkspace,
  final VoidCallback? onOpenCommitGraph,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<BranchControl> createState() => _BranchControlState();
}

class _BranchControlState extends ConsumerState<BranchControl> {
  static const _maxWidth = 192.0;

  final _card = AnchoredCardController();
  bool _busy = false;

  WorkspaceBranchActions? get _actions {
    final client = ref.read(hostConnectionProvider(widget.runtimeId)).value;
    return client == null
        ? null
        : .new(client: client, workspaceId: widget.workspace.id);
  }

  Future<void> _run(Future<String?> Function() change) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      final notice = await change();
      if (mounted && notice != null) showError(context, notice);
    } on Object catch (error) {
      if (mounted) showError(context, error);
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        refreshWorkspaceFiles(ref.invalidate);
        ref
          ..invalidate(workspaceMergeStateProvider)
          ..invalidate(workspaceHistoryProvider)
          ..invalidate(hostCatalogProvider(widget.runtimeId));
        refreshBranches(ref.invalidate);
      }
    }
  }

  BranchCommands _commands(
    WorkspaceBranchActions actions,
    MobileLocalBranchCatalog catalog,
    MobileProjectBranchFavorites? favorites,
  ) => .new(
    context: context,
    actions: actions,
    catalog: catalog,
    favorites: favorites,
    run: _run,
    onOpen: (branch) => _open(actions, catalog, branch),
    card: _card,
  );

  void _open(
    WorkspaceBranchActions actions,
    MobileLocalBranchCatalog? catalog,
    MobileLocalBranch branch,
  ) => unawaited(
    BranchSwitch(
      context: context,
      actions: actions,
      catalog: catalog,
      run: _run,
      onOpenWorkspace: widget.onOpenWorkspace,
    ).open(branch),
  );

  late final _names = branchNamesProvider(
    widget.runtimeId,
    widget.workspace.id,
  );
  late final _catalog = branchCatalogProvider(
    widget.runtimeId,
    widget.workspace.id,
  );
  late final _favorites = branchFavoritesProvider(
    widget.runtimeId,
    widget.workspace.projectId,
  );

  /// The names are read as soon as the mouse is here, so that the list is
  /// nearly always there when it opens.
  void _prepare() => ref.read(_names.future).ignore();

  /// Shows what is known and reads all of it again.
  void _refresh() {
    refreshIdle(ref, _names);
    refreshIdle(ref, _catalog);
    refreshIdle(ref, _favorites);
  }

  /// Whether the Host would still accept changes based on [catalog].
  bool _fresh(MobileLocalBranchCatalog? catalog, MobileGitSyncState? sync) =>
      catalog != null &&
      (sync == null ||
          (catalog.branch == sync.branch && catalog.headOid == sync.headOid));

  Future<void> _showCurrent(Offset position) async {
    final actions = _actions;
    if (actions == null || _busy) return;
    final sync = ref
        .read(workspaceSyncStateProvider(widget.runtimeId, widget.workspace.id))
        .value;
    final known = ref.read(_catalog).value;
    setState(() => _busy = true);
    try {
      if (known != null && !_fresh(known, sync)) refreshIdle(ref, _catalog);
      final (catalog, favorites) = await (
        _fresh(known, sync) ? Future.value(known!) : ref.read(_catalog.future),
        // The branches are of use without them.
        ref
            .read(_favorites.future)
            .then<MobileProjectBranchFavorites?>(
              (favorites) => favorites,
              onError: (_) => null,
            ),
      ).wait;
      if (!mounted) return;
      final current = catalog.find(catalog.branch);
      if (current != null) {
        _commands(actions, catalog, favorites).showMenu(current, position);
      }
    } on ParallelWaitError<Object?, (AsyncError?, AsyncError?)> catch (error) {
      if (mounted) showError(context, error.errors.$1?.error ?? error);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final runtimeId = widget.runtimeId;
    final client = ref.watch(hostConnectionProvider(runtimeId)).value;
    final sync = ref
        .watch(workspaceSyncStateProvider(runtimeId, widget.workspace.id))
        .value;
    final branch = sync?.branch ?? widget.workspace.branch;
    if (branch == null || client == null) return const SizedBox.shrink();
    final canSwitch =
        client.supportsWorkspaceGitBranchManage &&
        client.supportsWorkspaceBranchSwitch;
    final label = Tooltip(
      message: context.tr('Current Branch: {branch}', {'branch': branch}),
      child: Container(
        height: AleraWebTokens.statusBarHeight,
        constraints: const BoxConstraints(maxWidth: _maxWidth),
        padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
        decoration: const BoxDecoration(
          border: Border(left: BorderSide(color: AleraTokens.borderSubtle)),
        ),
        child: Row(
          mainAxisSize: .min,
          spacing: AleraTokens.space6,
          children: [
            const Icon(
              LucideIcons.gitBranch,
              size: AleraWebTokens.iconMd,
              color: AleraTokens.foregroundMuted,
            ),
            Flexible(
              child: Text(
                branch,
                overflow: .ellipsis,
                style: Theme.of(context).textTheme.labelSmall
                    ?.copyWith(color: AleraTokens.foregroundMuted),
              ),
            ),
            if (_busy)
              const SizedBox.square(
                dimension: AleraTokens.iconSm,
                child: ManagementSpinner.indeterminate(
                  size: AleraTokens.iconSm,
                  strokeWidth: AleraWebTokens.strokeThin,
                ),
              )
            else if (canSwitch)
              const Icon(
                LucideIcons.chevronDown,
                size: AleraTokens.iconSm,
                color: AleraTokens.foregroundMuted,
              ),
          ],
        ),
      ),
    );
    final Widget branchControl;
    if (!canSwitch) {
      branchControl = label;
    } else {
      final actions = WorkspaceBranchActions(
        client: client,
        workspaceId: widget.workspace.id,
      );
      branchControl = MouseRegion(
        onEnter: (_) => _prepare(),
        child: GestureDetector(
          onSecondaryTapUp: (click) =>
              unawaited(_showCurrent(click.globalPosition)),
          child: AnchoredCard(
            controller: _card,
            onOpened: _refresh,
            card: (_) => Consumer(
              builder: (context, ref, _) {
                final read = ref.watch(_catalog);
                final favorites = ref.watch(_favorites).value;
                final names = ref.watch(_names);
                final known = read.value;
                final catalog = _fresh(known, sync) ? known : null;
                return BranchList(
                  listing: .merge(
                    names: names.value,
                    catalog: catalog,
                    workspaces:
                        ref
                            .watch(hostCatalogProvider(runtimeId))
                            .value
                            ?.workspacesOf(widget.workspace.projectId) ??
                        const [],
                    favorites: favorites,
                  ),
                  error: read.isLoading ? null : read.error,
                  busy: _busy,
                  onOpen: (branch) => _open(actions, catalog, branch),
                  commands: catalog == null
                      ? null
                      : _commands(actions, catalog, favorites),
                  onClose: _card.hide,
                );
              },
            ),
            child: label,
          ),
        ),
      );
    }
    final onOpenCommitGraph = widget.onOpenCommitGraph;
    if (onOpenCommitGraph == null) return branchControl;
    final graphLabel = context.tr('Open Commit Graph');
    return Row(
      mainAxisSize: .min,
      children: [
        Flexible(child: branchControl),
        Semantics(
          button: true,
          label: graphLabel,
          child: Tooltip(
            message: graphLabel,
            child: Material(
              color: Colors.transparent,
              child: InkWell(
                key: const ValueKey<String>('workspace-git-graph-status'),
                onTap: onOpenCommitGraph,
                mouseCursor: WidgetStateMouseCursor.clickable,
                child: Container(
                  height: AleraWebTokens.statusBarHeight,
                  padding: const EdgeInsets.symmetric(
                    horizontal: AleraTokens.space6,
                  ),
                  decoration: const BoxDecoration(
                    border: Border(
                      left: BorderSide(color: AleraTokens.borderSubtle),
                    ),
                  ),
                  child: const Icon(
                    LucideIcons.gitGraph,
                    size: AleraWebTokens.iconMd,
                    color: AleraTokens.foregroundMuted,
                  ),
                ),
              ),
            ),
          ),
        ),
      ],
    );
  }
}
