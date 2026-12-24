import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/menus/alera_dropdown_entry.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:flutter/material.dart';

enum _Option { smart, manual, name, archived }

/// Title, waiting count and the search, options and add tools.
class ManagementBotsHeader extends StatelessWidget {
  const ManagementBotsHeader({
    super.key,
    required this.expanded,
    required this.waiting,
    required this.searching,
    required this.canSearch,
    required this.sort,
    required this.showArchived,
    required this.onToggle,
    required this.onSearch,
    required this.onSort,
    required this.onShowArchived,
    required this.onNewBot,
    required this.onBrowseTemplates,
  });

  final bool expanded;
  final int waiting;
  final bool searching;
  final bool canSearch;
  final ManagementBotSort sort;
  final bool showArchived;
  final VoidCallback onToggle;
  final VoidCallback onSearch;
  final ValueChanged<ManagementBotSort> onSort;
  final VoidCallback onShowArchived;
  final VoidCallback? onNewBot;
  final VoidCallback? onBrowseTemplates;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space6),
      child: Row(
        children: [
          Expanded(
            child: Semantics(
              header: true,
              expanded: expanded,
              child: TextButton.icon(
                key: const Key('sidebar-bots-collapse'),
                style: TextButton.styleFrom(
                  alignment: Alignment.centerLeft,
                  padding: const EdgeInsets.symmetric(
                    horizontal: AleraTokens.space4,
                  ),
                  minimumSize: const Size(0, AleraTokens.space32),
                  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  textStyle: theme.textTheme.labelMedium,
                ),
                onPressed: onToggle,
                icon: Icon(
                  expanded ? AleraIcons.chevronDown : AleraIcons.chevronRight,
                  size: AleraTokens.iconLg,
                ),
                label: Row(
                  children: [
                    Flexible(
                      child: Text(
                        context.tr('Bots'),
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    if (waiting > 0) ...[
                      const SizedBox(width: AleraTokens.space6),
                      Tooltip(
                        message: context.tr('Needs You'),
                        child: Text(
                          '$waiting',
                          key: const Key('sidebar-bots-waiting'),
                          style: theme.textTheme.labelSmall?.copyWith(
                            color: AleraTokens.warning,
                          ),
                        ),
                      ),
                    ],
                  ],
                ),
              ),
            ),
          ),
          if (canSearch)
            AleraIconButton(
              key: const Key('sidebar-bots-search'),
              tooltip: 'Search Bots',
              icon: searching ? AleraIcons.searchOff : AleraIcons.search,
              minSize: AleraTokens.space24,
              onPressed: onSearch,
            ),
          _menu<_Option>(
            context,
            key: const Key('sidebar-bots-more'),
            tooltip: 'Bot Options',
            icon: AleraIcons.tune,
            items: [
              _entry(
                _Option.manual,
                'Sort Manually',
                selected: sort == ManagementBotSort.manual,
              ),
              _entry(
                _Option.smart,
                'Sort by Attention and Activity',
                selected: sort == ManagementBotSort.smart,
              ),
              _entry(
                _Option.name,
                'Sort by Name',
                selected: sort == ManagementBotSort.name,
              ),
              const PopupMenuDivider(),
              _entry(_Option.archived, 'Show Archived', selected: showArchived),
            ],
            onSelected: (option) => switch (option) {
              _Option.smart => onSort(ManagementBotSort.smart),
              _Option.manual => onSort(ManagementBotSort.manual),
              _Option.name => onSort(ManagementBotSort.name),
              _Option.archived => onShowArchived(),
            },
          ),
          _menu<bool>(
            context,
            key: const Key('management-bot-add'),
            tooltip: 'New Bot',
            icon: AleraIcons.add,
            enabled: onNewBot != null,
            items: [
              _entry(false, 'Start From Scratch', icon: AleraIcons.add),
              _entry(true, 'Browse Templates', icon: AleraIcons.gridView),
            ],
            onSelected: (templates) =>
                templates ? onBrowseTemplates?.call() : onNewBot?.call(),
          ),
        ],
      ),
    );
  }

  AleraDropdownEntry<T> _entry<T>(
    T value,
    String label, {
    bool selected = false,
    IconData? icon,
  }) => AleraDropdownEntry<T>(
    value: value,
    label: label,
    selected: selected,
    leading: icon == null
        ? null
        : Icon(
            icon,
            size: AleraTokens.iconMd,
            color: AleraTokens.foregroundMuted,
          ),
  );

  Widget _menu<T>(
    BuildContext context, {
    required Key key,
    required String tooltip,
    required IconData icon,
    required List<PopupMenuEntry<T>> items,
    required ValueChanged<T> onSelected,
    bool enabled = true,
  }) => Builder(
    builder: (anchor) => AleraIconButton(
      key: key,
      tooltip: tooltip,
      icon: icon,
      minSize: AleraTokens.space24,
      onPressed: enabled
          ? () async {
              final box = anchor.findRenderObject()! as RenderBox;
              final overlay =
                  Overlay.of(anchor).context.findRenderObject()! as RenderBox;
              final chosen = await showMenu<T>(
                context: anchor,
                position: RelativeRect.fromRect(
                  box.localToGlobal(
                        box.size.bottomLeft(Offset.zero),
                        ancestor: overlay,
                      ) &
                      Size.zero,
                  Offset.zero & overlay.size,
                ),
                constraints: const BoxConstraints(
                  minWidth: AleraTokens.contextMenuWidth,
                ),
                color: AleraTokens.surface,
                shape: RoundedRectangleBorder(
                  borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
                  side: const BorderSide(color: AleraTokens.border),
                ),
                items: items,
              );
              if (chosen != null) onSelected(chosen);
            }
          : null,
    ),
  );
}
