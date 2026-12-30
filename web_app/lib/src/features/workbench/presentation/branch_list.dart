import 'dart:async';

import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/workbench/application/workspace_branches.dart';
import 'package:alera_web/src/features/workbench/domain/path_tree.dart';
import 'package:alera_web/src/features/workbench/presentation/branch_commands.dart';
import 'package:alera_web/src/features/workbench/presentation/dense_field.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The branches of a workspace with a search, to switch to one of them.
class const BranchList({
  super.key,

  /// Null while nothing is known.
  required final BranchListing? listing,

  /// Why the Host does not say more about the branches.
  required final Object? error,
  required final bool busy,
  required final ValueChanged<MobileLocalBranch> onOpen,

  /// Null while only the names are known.
  required final BranchCommands? commands,
  required final VoidCallback onClose,
}) extends StatefulWidget {
  @override
  State<BranchList> createState() => _BranchListState();
}

class _BranchListState extends State<BranchList> {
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
    child: switch (widget) {
      BranchList(:final listing?) => _branches(listing),
      BranchList(:final error?) => Padding(
        padding: const EdgeInsets.all(AleraTokens.space12),
        child: Tr(errorText(error)),
      ),
      _ => const Center(child: ManagementSpinner.indeterminate()),
    },
  );

  Widget _branches(BranchListing listing) {
    final commands = widget.commands;
    final catalog = listing.catalog;
    final needle = _search.text.trim().toLowerCase();
    bool found(MobileLocalBranch branch) =>
        branch.name.toLowerCase().contains(needle);
    final current = listing.find(listing.current);
    final starred = {...?listing.favorites?.branches};
    final others = [
      for (final branch in listing.local)
        if (branch.name != listing.current && found(branch)) branch,
    ];
    final local = {for (final branch in listing.local) branch.name};
    final remotes = [
      for (final branch in listing.remote)
        if (found(branch) &&
            !local.contains(branch.name.split('/').skip(1).join('/')))
          branch,
    ];
    final favorites = [
      for (final branch in [...others, ...remotes])
        if (starred.contains(branch.name)) branch,
    ];
    final muted = Theme.of(context).textTheme.bodySmall
        ?.copyWith(color: AleraTokens.foregroundMuted);
    List<Widget Function()> tree(List<MobileLocalBranch> branches) => [
      for (final row in pathTree([
        for (final branch in branches)
          if (!starred.contains(branch.name)) (branch.name, branch),
      ]))
        if (row.value case final branch?)
          () => _row(branch, name: row.name, depth: row.depth)
        else
          () => Padding(
            padding: EdgeInsets.fromLTRB(
              AleraTokens.space8 + AleraTokens.space16 * row.depth,
              AleraTokens.space4,
              AleraTokens.space8,
              AleraTokens.space4,
            ),
            child: Text(row.name, style: muted),
          ),
    ];
    final rows = [
      if (current != null && found(current)) () => _row(current),
      for (final branch in favorites) () => _row(branch, favorite: true),
      ...tree(others),
      if (remotes.isNotEmpty) ...[
        () => Padding(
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
                onPressed:
                    catalog != null &&
                        catalog.canMutate &&
                        current != null &&
                        !widget.busy
                    ? () {
                        widget.onClose();
                        unawaited(commands!.create(current));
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
              if (catalog == null)
                if (widget.error case final error?)
                  Tr(errorText(error), style: muted)
                else
                  const LinearProgressIndicator(
                    minHeight: AleraWebTokens.strokeThin,
                  ),
              if (catalog != null && catalog.operationInProgress)
                Tr(
                  'Finish the merge or rebase in this workspace first.',
                  style: muted,
                ),
              if (catalog != null &&
                  (catalog.truncated || catalog.remoteTruncated))
                Tr(
                  'This repository has too many branches, so some actions are off.',
                  style: muted,
                ),
            ],
          ),
        ),
        const Divider(height: 1, color: AleraTokens.borderSubtle),
        Expanded(
          child: rows.isEmpty
              ? Padding(
                  padding: const EdgeInsets.all(AleraTokens.space12),
                  child: Tr('No matching branches.', style: muted),
                )
              : ListView.builder(
                  padding: const EdgeInsets.all(AleraTokens.space4),
                  itemCount: rows.length,
                  itemBuilder: (_, index) => rows[index](),
                ),
        ),
      ],
    );
  }

  Widget _row(
    MobileLocalBranch branch, {
    String? name,
    int depth = 0,
    bool favorite = false,
  }) {
    final current = !branch.remote && branch.name == widget.listing?.current;
    final elsewhere = !current && branch.workspaceName != null;
    final enabled =
        !widget.busy &&
        (branch.remote
            ? widget.listing?.catalog?.canMutate ?? false
            : !current);
    final text = Theme.of(context).textTheme.bodySmall;
    final commands = widget.busy ? null : widget.commands;
    final menu = commands == null
        ? null
        : (Offset position) {
            widget.onClose();
            commands.showMenu(branch, position);
          };
    return Tooltip(
      message: elsewhere
          ? context.tr('Open in {workspace}', {
              'workspace': branch.workspaceName,
            })
          : branch.name,
      child: HoldForMenu(
        onMenu: menu,
        child: InkWell(
          borderRadius: .circular(AleraTokens.radiusMd),
          onTap: enabled
              ? () {
                  widget.onClose();
                  widget.onOpen(branch);
                }
              : null,
          onSecondaryTapUp: menu == null
              ? null
              : (click) => menu(click.globalPosition),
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
      ),
    );
  }
}
