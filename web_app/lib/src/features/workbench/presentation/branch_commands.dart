import 'dart:async';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/anchored_card.dart';
import 'package:alera_web/src/app/context_menu.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/workbench/application/workspace_branch_actions.dart';
import 'package:alera_web/src/features/workbench/application/workspace_merge.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Switches between the branches of one workspace. Their names are enough for
/// this.
class const BranchSwitch({
  required final BuildContext context,
  required final WorkspaceBranchActions actions,

  /// Needed to check out a remote branch.
  required final MobileLocalBranchCatalog? catalog,

  /// Runs one change and shows what went wrong with it.
  required final Future<void> Function(Future<String?> Function() change) run,
  required final ValueChanged<String> onOpenWorkspace,
}) {
  /// Shows [branch] here, or the workspace that already has it.
  Future<void> open(MobileLocalBranch branch) async {
    if (branch.workspaceId case final workspace?) {
      if (workspace != actions.workspaceId) onOpenWorkspace(workspace);
      return;
    }
    final confirmed = await confirmAction(
      context,
      title: context.tr('Switch to {branch}?', {'branch': branch.name}),
      message: 'The files of this workspace change. Open terminals and running agents continue with the files of the new branch.',
      action: 'Switch',
    );
    if (!confirmed || !context.mounted) return;
    await run(() async {
      if (branch.remote) {
        await actions.checkOut(catalog!, branch);
      } else {
        await actions.switchTo(branch.name);
      }
      return null;
    });
  }
}

/// Creates, renames, deletes and joins branches of one workspace.
class const BranchCommands({
  required final BuildContext context,
  required final WorkspaceBranchActions actions,
  required final MobileLocalBranchCatalog catalog,
  required final MobileProjectBranchFavorites? favorites,

  /// Runs one change and shows what went wrong with it.
  required final Future<void> Function(Future<String?> Function() change) run,
  required final ValueChanged<MobileLocalBranch> onOpen,

  /// The branch list the menu belongs to. It stays open while the menu is, and
  /// closes with every choice but the one about favorites.
  required final AnchoredCardController card,
}) {
  WorkspaceMerge get _merge =>
      .new(client: actions.client, workspaceId: actions.workspaceId);

  Future<void> _change(Future<void> Function() change) => run(() async {
    await change();
    return null;
  });

  Future<void> create(MobileLocalBranch source) async {
    final name = await askName(
      context,
      title: context.tr('New Branch From {branch}', {'branch': source.name}),
      current: '',
      action: 'Create and Switch',
      invalid: (name) => invalidBranchName(catalog, name),
    );
    if (name == null || !context.mounted) return;
    await _change(() => actions.create(catalog, source, name));
  }

  Future<void> _integrate(
    MobileLocalBranch branch, {
    required bool rebase,
  }) async {
    final names = {'branch': branch.name, 'current': catalog.branch};
    final confirmed = await confirmAction(
      context,
      title: context.tr(
        rebase
            ? 'Rebase {current} Onto {branch}?'
            : 'Merge {branch} Into {current}?',
        names,
      ),
      message: context.tr(
        rebase
            ? 'The commits of {current} are written again on top of {branch}. Do not do this to commits others already use.'
            : 'This can create a merge commit on {current}.',
        names,
      ),
      action: rebase ? 'Rebase' : 'Merge',
    );
    if (!confirmed || !context.mounted) return;
    await run(() => rebase ? _merge.rebaseOnto(branch) : _merge.merge(branch));
  }

  Future<void> _rename(MobileLocalBranch branch) async {
    final name = await askName(
      context,
      title: 'Rename Branch',
      current: branch.name,
      invalid: (name) =>
          name == branch.name ? null : invalidBranchName(catalog, name),
    );
    if (name == null || !context.mounted) return;
    await _change(() => actions.rename(catalog, branch, name));
  }

  Future<void> _delete(MobileLocalBranch branch) async {
    final confirmed = await confirmAction(
      context,
      title: context.tr('Delete {branch}?', {'branch': branch.name}),
      message: 'Its commits are part of the current branch and are kept. A branch of the same name on a remote is not deleted.',
      action: 'Delete',
    );
    if (!confirmed || !context.mounted) return;
    await _change(() => actions.delete(catalog, branch));
  }

  void _favorite(MobileLocalBranch branch, {required bool favorite}) {
    final shown = favorites!;
    unawaited(
      _change(
        () => actions.client.compareAndSetProjectGitFavorites(
          projectId: catalog.projectId,
          expected: shown,
          value: [
            for (final name in shown.branches)
              if (name != branch.name) name,
            if (favorite) branch.name,
          ],
        ),
      ),
    );
  }

  void showMenu(MobileLocalBranch branch, Offset position) {
    final current = !branch.remote && branch.name == catalog.branch;
    final elsewhere =
        !current &&
        branch.workspaceId != null &&
        branch.workspaceId != catalog.workspaceId;
    final change = catalog.canMutate;
    final remote =
        catalog.remoteActions &&
        !catalog.operationInProgress &&
        actions.client.supportsWorkspaceGitBranchRemote;
    final starred = favorites?.branches.contains(branch.name) ?? false;
    MenuEntry entry(
      String label,
      IconData icon,
      Future<void> Function() action, {
      bool enabled = true,
      bool keepsList = false,
    }) => .new(
      label: label,
      icon: icon,
      onSelected: enabled
          ? () {
              if (!keepsList) card.hide();
              unawaited(action());
            }
          : null,
    );
    unawaited(
      card.holdOpen(
        showContextMenu(context, position, [
          entry(
            elsewhere ? 'Open Its Workspace' : 'Switch to Branch',
            elsewhere ? LucideIcons.layers : LucideIcons.gitBranch,
            () async => onOpen(branch),
            enabled: !current,
          ),
          if (!branch.remote) ...[
            entry(
              'New Branch From Here',
              LucideIcons.gitBranchPlus,
              () => create(branch),
              enabled: change,
            ),
            MenuEntry.divider,
            entry(
              'Pull Branch',
              LucideIcons.arrowDown,
              () => _change(() => actions.transfer(catalog, branch, .pull)),
              enabled: remote && branch.upstream != null,
            ),
            entry(
              'Push Branch',
              LucideIcons.arrowUp,
              () => _change(() => actions.transfer(catalog, branch, .push)),
              enabled: remote && catalog.find(branch.name) != null,
            ),
          ],
          MenuEntry.divider,
          entry(
            'Copy Branch Name',
            LucideIcons.copy,
            () => Clipboard.setData(.new(text: branch.name)),
          ),
          if (favorites != null)
            entry(
              starred ? 'Remove From Favorites' : 'Add to Favorites',
              starred ? LucideIcons.starOff : LucideIcons.star,
              () async => _favorite(branch, favorite: !starred),
              keepsList: true,
            ),
          if (!branch.remote)
            entry(
              'Rename Branch',
              LucideIcons.pencil,
              () => _rename(branch),
              enabled: change && !current && !branch.protected,
            ),
          if (!current && actions.client.supportsWorkspaceGitIntegrate) ...[
            MenuEntry.divider,
            entry(
              'Merge Into Current Branch',
              LucideIcons.gitMerge,
              () => _integrate(branch, rebase: false),
              enabled: change,
            ),
            entry(
              'Rebase Current Branch Onto This',
              LucideIcons.gitPullRequestArrow,
              () => _integrate(branch, rebase: true),
              enabled: change,
            ),
          ],
          if (!branch.remote) ...[
            MenuEntry.divider,
            entry(
              current || branch.protected || branch.merged
                  ? 'Delete Branch'
                  : 'Delete Branch (Not Merged)',
              LucideIcons.trash2,
              () => _delete(branch),
              enabled: catalog.permits(.delete, branch),
            ),
          ],
        ]),
      ),
    );
  }
}
