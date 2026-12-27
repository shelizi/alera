import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/features/workbench/domain/graph_options.dart';
import 'package:alera_web/src/features/workbench/domain/merged_branches.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:alera_web/src/features/workbench/presentation/search_menu.dart';
import 'package:flutter/material.dart';

/// Chooses the branches of the commit graph, and the shared favorites.
class const BranchViewMenu({
  super.key,
  required final GraphOptions options,
  required final String? current,
  required final List<MobileWorkspaceGitRef> branches,

  /// Null when the Host does not share them.
  required final Set<String>? favorites,
  required final ValueChanged<GraphOptions> onChanged,
  required final void Function(String branch, {required bool favorite})
  onFavorite,
}) extends StatelessWidget {
  static const _size = Size(320, 320);

  @override
  Widget build(BuildContext context) => SearchMenu(
    size: _size,
    rows: (search, close) => _rows(context, search, (options) {
      close();
      onChanged(options);
    }),
    button: (context, toggle) => MenuLabel(
      tooltip: 'Branch Perspective',
      text: switch (options) {
        GraphOptions(view: favoriteHistory) => context.tr('Favorite Branches'),
        GraphOptions(view: allHistory) => context.tr('All Branches'),
        GraphOptions(head: true) => 'HEAD',
        _ => options.view.branch ?? current ?? context.tr('Current Branch'),
      },
      onTap: toggle,
    ),
  );

  List<WidgetBuilder> _rows(
    BuildContext context,
    String search,
    ValueChanged<GraphOptions> select,
  ) {
    final starred = favorites ?? const <String>{};
    bool named(String name) =>
        name.toLowerCase().contains(search) ||
        context.tr(name).toLowerCase().contains(search);
    final found = [
      for (final branch in branches)
        if (branch.name.toLowerCase().contains(search)) branch,
    ];
    final (mine, liked, others) = (
      <MobileWorkspaceGitRef>[],
      <MobileWorkspaceGitRef>[],
      <MobileWorkspaceGitRef>[],
    );
    for (final branch in found) {
      (!branch.remote && branch.name == current
              ? mine
              : !branch.remote && starred.contains(branch.name)
              ? liked
              : others)
          .add(branch);
    }
    final count = branches
        .where((branch) => !branch.remote && starred.contains(branch.name))
        .length;
    return [
      if (favorites != null && named('Favorite Branches'))
        (context) => MenuChoice(
          text: '${context.tr('Favorite Branches')} ($count)',
          selected: options.view == favoriteHistory,
          icon: const Icon(
            Icons.star_rounded,
            size: AleraTokens.space16,
            color: AleraTokens.warning,
          ),
          onTap: () => select(options.show(favoriteHistory)),
        ),
      if ('head'.contains(search))
        (_) => MenuChoice(
          text: 'HEAD',
          selected: options.view == headHistory && options.head,
          onTap: () => select(options.show(headHistory, head: true)),
        ),
      if (named('All Branches'))
        (context) => MenuChoice(
          text: context.tr('All Branches'),
          selected: options.view == allHistory,
          onTap: () => select(options.show(allHistory)),
        ),
      if (mine.isNotEmpty) _section('Current Branch', AleraTokens.accent),
      for (final branch in mine) _branch(branch, select, current: true),
      if (liked.isNotEmpty)
        _section('Favorite Branches', AleraTokens.warning, count: liked.length),
      for (final branch in liked) _branch(branch, select),
      if (others.isNotEmpty)
        _section('Other Branches', AleraTokens.foregroundMuted),
      for (final branch in others) _branch(branch, select),
    ];
  }

  WidgetBuilder _section(String title, Color color, {int? count}) =>
      (context) => Align(
        alignment: .bottomLeft,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(
            AleraTokens.space12,
            0,
            0,
            AleraTokens.space4,
          ),
          child: Text(
            [context.tr(title), ?count].join(' · '),
            style: Theme.of(context).textTheme.labelSmall
                ?.copyWith(color: color, fontWeight: .w700),
          ),
        ),
      );

  WidgetBuilder _branch(
    MobileWorkspaceGitRef branch,
    ValueChanged<GraphOptions> select, {
    bool current = false,
  }) {
    final MobileWorkspaceGitRef(:name, :remote) = branch;
    final favorite = !remote && (favorites?.contains(name) ?? false);
    final view = current ? headHistory : branchHistory(name, remote: remote);
    return (context) => MenuChoice(
      key: ValueKey((name, remote)),
      text: name,
      selected: options.view == view && !options.head,
      color: current
          ? AleraTokens.accentSubtle
          : favorite
          ? AleraTokens.warning.withValues(alpha: .1)
          : null,
      tag: current ? context.tr('Current') : null,
      onTap: () => select(options.show(view)),
      // The Host shares favorites of local branches only.
      trailing: favorites == null || remote
          ? null
          : IconAction(
              tooltip: favorite ? 'Remove from Favorites' : 'Add to Favorites',
              icon: favorite ? Icons.star_rounded : Icons.star_border_rounded,
              size: AleraTokens.space24,
              onPressed: () => onFavorite(name, favorite: !favorite),
            ),
    );
  }
}

/// Whether merged branches are shown.
class const MergedBranchesMenu({
  super.key,
  required final MergedBranches value,
  required final ValueChanged<MergedBranches> onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => MenuAnchor(
    menuChildren: [
      for (final choice in MergedBranches.values)
        MenuItemButton(
          leadingIcon: choice == value
              ? const Icon(Icons.check, size: AleraTokens.space16)
              : const SizedBox(width: AleraTokens.space16),
          onPressed: () => onChanged(choice),
          child: Tr(choice.label),
        ),
    ],
    builder: (context, menu, _) => MenuLabel(
      tooltip: 'Merged Branch Visibility',
      text: context.tr(value.label),
      onTap: () => menu.isOpen ? menu.close() : menu.open(),
    ),
  );
}

/// The branch that decides what is merged.
class const MergedIntoMenu({
  super.key,
  required final String? current,

  /// Null follows [current].
  required final String? value,
  required final List<MobileWorkspaceGitRef> branches,
  required final ValueChanged<String?> onChanged,
}) extends StatelessWidget {
  static const _size = Size(280, 300);

  @override
  Widget build(BuildContext context) => SearchMenu(
    size: _size,
    rows: (search, close) {
      void select(String? branch) {
        close();
        onChanged(branch);
      }

      return [
        if (context.tr('Current Branch').toLowerCase().contains(search) ||
            (current?.toLowerCase().contains(search) ?? false))
          (context) => MenuChoice(
            text: current == null
                ? context.tr('Current Branch')
                : '$current (${context.tr('Current')})',
            selected: value == null,
            onTap: () => select(null),
          ),
        for (final MobileWorkspaceGitRef(:name) in branches)
          if (name != current && name.toLowerCase().contains(search))
            (_) => MenuChoice(
              text: name,
              selected: value == name,
              onTap: () => select(name),
            ),
      ];
    },
    button: (context, toggle) => MenuLabel(
      tooltip: 'Merged Into',
      text:
          '${context.tr('Merged Into')}: '
          '${value ?? current ?? context.tr('Current Branch')}',
      onTap: toggle,
    ),
  );
}
