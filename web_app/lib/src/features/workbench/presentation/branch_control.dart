import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/anchored_card.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/application/workspace_branch_actions.dart';
import 'package:alera_web/src/features/workbench/application/workspace_history.dart';
import 'package:alera_web/src/features/workbench/application/workspace_merge.dart';
import 'package:alera_web/src/features/workbench/domain/path_tree.dart';
import 'package:alera_web/src/features/workbench/presentation/branch_commands.dart';
import 'package:alera_web/src/features/workbench/presentation/dense_field.dart';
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
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<BranchControl> createState() => _BranchControlState();
}

class _BranchControlState extends ConsumerState<BranchControl> {
  static const _maxWidth = 192.0;

  final _card = AnchoredCardController();
  Future<BranchListing>? _listing;
  bool _busy = false;

  WorkspaceBranchActions? get _actions {
    final client = ref.read(hostConnectionProvider(widget.runtimeId)).value;
    return client == null
        ? null
        : .new(client: client, workspaceId: widget.workspace.id);
  }

  Future<BranchListing> _load(WorkspaceBranchActions actions) async {
    final catalog = await actions.load();
    MobileProjectBranchFavorites? favorites;
    if (actions.client.supportsProjectGitFavorites) {
      try {
        favorites = await actions.client.loadProjectGitFavorites(
          catalog.projectId,
        );
      } on Object {
        // The branches are of use without them.
      }
    }
    return (catalog: catalog, favorites: favorites);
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
      }
    }
  }

  BranchCommands _commands(
    WorkspaceBranchActions actions,
    BranchListing listing,
  ) => .new(
    context: context,
    actions: actions,
    listing: listing,
    run: _run,
    onOpenWorkspace: widget.onOpenWorkspace,
  );

  Future<void> _showCurrent(Offset position) async {
    final actions = _actions;
    if (actions == null || _busy) return;
    setState(() => _busy = true);
    try {
      final listing = await _load(actions);
      if (!mounted) return;
      final current = listing.catalog.find(listing.catalog.branch);
      if (current != null) {
        _commands(actions, listing).showMenu(current, position);
      }
    } on Object catch (error) {
      if (mounted) showError(context, error);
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
                child: CircularProgressIndicator(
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
    if (!canSwitch) return label;
    return GestureDetector(
      onSecondaryTapUp: (click) =>
          unawaited(_showCurrent(click.globalPosition)),
      child: AnchoredCard(
        controller: _card,
        onOpened: () {
          final actions = _actions;
          _listing = actions == null ? null : (_load(actions)..ignore());
        },
        card: (_) => _BranchList(
          listing: _listing,
          busy: _busy,
          commands: (listing) => _commands(
            WorkspaceBranchActions(
              client: client,
              workspaceId: widget.workspace.id,
            ),
            listing,
          ),
          onClose: _card.hide,
        ),
        child: label,
      ),
    );
  }
}

class const _BranchList({
  required final Future<BranchListing>? listing,
  required final bool busy,
  required final BranchCommands Function(BranchListing listing) commands,
  required final VoidCallback onClose,
}) extends StatefulWidget {
  @override
  State<_BranchList> createState() => _BranchListState();
}

class _BranchListState extends State<_BranchList> {
  static const _size = Size(288, 340);

  final _search = TextEditingController();

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => SizedBox.fromSize(
    size: _size,
    child: FutureBuilder(
      future: widget.listing,
      builder: (context, snapshot) => switch (snapshot) {
        AsyncSnapshot(error: final error?) => Padding(
          padding: const EdgeInsets.all(AleraTokens.space12),
          child: Tr(errorText(error)),
        ),
        AsyncSnapshot(data: final listing?) => _branches(listing),
        _ => const Center(child: CircularProgressIndicator()),
      },
    ),
  );

  Widget _branches(BranchListing listing) {
    final commands = widget.commands(listing);
    final catalog = listing.catalog;
    final needle = _search.text.trim().toLowerCase();
    bool found(MobileLocalBranch branch) =>
        branch.name.toLowerCase().contains(needle);
    final current = catalog.find(catalog.branch);
    final starred = {...?listing.favorites?.branches};
    final others = [
      for (final branch in catalog.items)
        if (branch.name != catalog.branch && found(branch)) branch,
    ];
    final remotes = [
      for (final branch in catalog.remoteItems ?? const <MobileLocalBranch>[])
        if (found(branch) &&
            catalog.find(branch.name.split('/').skip(1).join('/')) == null)
          branch,
    ];
    final favorites = [
      for (final branch in [...others, ...remotes])
        if (starred.contains(branch.name)) branch,
    ];
    final muted = Theme.of(context).textTheme.bodySmall
        ?.copyWith(color: AleraTokens.foregroundMuted);
    List<Widget> tree(List<MobileLocalBranch> branches) => [
      for (final row in pathTree([
        for (final branch in branches)
          if (!starred.contains(branch.name)) (branch.name, branch),
      ]))
        if (row.value case final branch?)
          _row(commands, branch, name: row.name, depth: row.depth)
        else
          Padding(
            padding: EdgeInsets.fromLTRB(
              AleraTokens.space8 + AleraTokens.space16 * row.depth,
              AleraTokens.space4,
              AleraTokens.space8,
              AleraTokens.space4,
            ),
            child: Text(row.name, style: muted),
          ),
    ];
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Padding(
          padding: const EdgeInsets.all(AleraTokens.space8),
          child: Column(
            crossAxisAlignment: .stretch,
            spacing: AleraTokens.space8,
            children: [
              OutlinedButton.icon(
                onPressed: catalog.canMutate && current != null && !widget.busy
                    ? () {
                        widget.onClose();
                        unawaited(commands.create(current));
                      }
                    : null,
                icon: const Icon(LucideIcons.plus, size: AleraWebTokens.iconMd),
                label: const Tr('Create Local Branch'),
              ),
              DenseField(
                controller: _search,
                hintText: 'Search branches',
                onChanged: (_) => setState(() {}),
              ),
              if (catalog.operationInProgress)
                Tr(
                  'Finish the merge or rebase in this workspace first.',
                  style: muted,
                ),
              if (catalog.truncated || catalog.remoteTruncated)
                Tr(
                  'This repository has too many branches to list them all, so some actions are off.',
                  style: muted,
                ),
            ],
          ),
        ),
        const Divider(height: 1, color: AleraTokens.borderSubtle),
        Expanded(
          child: ListView(
            padding: const EdgeInsets.all(AleraTokens.space4),
            children: [
              if (current != null && found(current)) _row(commands, current),
              for (final branch in favorites)
                _row(commands, branch, favorite: true),
              ...tree(others),
              if (remotes.isNotEmpty) ...[
                Padding(
                  padding: const EdgeInsets.fromLTRB(
                    AleraTokens.space8,
                    AleraTokens.space12,
                    AleraTokens.space8,
                    AleraTokens.space4,
                  ),
                  child: Tr('Remote Branches', style: muted),
                ),
                ...tree(remotes),
              ],
              if ((current == null || !found(current)) &&
                  others.isEmpty &&
                  remotes.isEmpty)
                Padding(
                  padding: const EdgeInsets.all(AleraTokens.space8),
                  child: Tr('No matching branches.', style: muted),
                ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _row(
    BranchCommands commands,
    MobileLocalBranch branch, {
    String? name,
    int depth = 0,
    bool favorite = false,
  }) {
    final current = !branch.remote && branch.name == commands.catalog.branch;
    final elsewhere = !current && branch.workspaceName != null;
    final enabled =
        !widget.busy && (branch.remote ? commands.catalog.canMutate : !current);
    final text = Theme.of(context).textTheme.bodySmall;
    return Tooltip(
      message: elsewhere
          ? context.tr('Open in {workspace}', {
              'workspace': branch.workspaceName,
            })
          : branch.name,
      child: InkWell(
        borderRadius: .circular(AleraTokens.radiusMd),
        onTap: enabled
            ? () {
                widget.onClose();
                unawaited(commands.open(branch));
              }
            : null,
        onSecondaryTapUp: widget.busy
            ? null
            : (click) {
                widget.onClose();
                commands.showMenu(branch, click.globalPosition);
              },
        child: Container(
          height: AleraWebTokens.stripButtonSize,
          padding: EdgeInsets.only(
            left: AleraTokens.space8 + AleraTokens.space16 * depth,
            right: AleraTokens.space8,
          ),
          child: Row(
            spacing: AleraTokens.space8,
            children: [
              Icon(
                current
                    ? LucideIcons.check
                    : favorite
                    ? LucideIcons.star
                    : elsewhere
                    ? LucideIcons.layers
                    : branch.remote
                    ? LucideIcons.cloud
                    : LucideIcons.gitBranch,
                size: AleraWebTokens.iconMd,
                color: current
                    ? AleraTokens.accent
                    : AleraTokens.foregroundMuted,
              ),
              Expanded(
                child: Text(
                  name ?? branch.name,
                  overflow: .ellipsis,
                  style: text?.copyWith(
                    color: current
                        ? AleraTokens.accent
                        : AleraTokens.foreground,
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
