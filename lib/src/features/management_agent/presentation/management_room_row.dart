import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:flutter/material.dart';

/// The group chat above the Bots. It opens in the main work area.
class ManagementRoomRow extends StatelessWidget {
  const ManagementRoomRow({
    super.key,
    required this.selected,
    required this.onTap,
  });

  /// Height with its padding, for a parent that shares out the space.
  static const extent = AleraTokens.space32 + AleraTokens.space4;

  final bool selected;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(
      AleraTokens.space6,
      AleraTokens.space4,
      AleraTokens.space6,
      0,
    ),
    child: Material(
      type: MaterialType.transparency,
      child: Semantics(
        button: true,
        selected: selected,
        child: InkWell(
          key: const Key('sidebar-group-chat'),
          borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
          onTap: onTap,
          child: Ink(
            height: AleraTokens.space32,
            padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space6),
            decoration: BoxDecoration(
              color: selected ? AleraTokens.accentSubtle : null,
              borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
            ),
            child: Row(
              children: [
                const Icon(
                  AleraIcons.groupChat,
                  size: AleraTokens.iconLg,
                  color: AleraTokens.foregroundMuted,
                ),
                const SizedBox(width: AleraTokens.space8),
                Expanded(
                  child: Text(
                    context.tr('Group Chat'),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.bodyMedium
                        ?.copyWith(color: AleraTokens.foreground),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    ),
  );
}
