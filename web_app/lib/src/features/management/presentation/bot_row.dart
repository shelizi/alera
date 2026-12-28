import 'package:alera_management/alera_management.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/hover_builder.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// One line of the Bots in the sidebar: a click opens it, a right click or the
/// button under the mouse shows what else can be done.
class const BotRow({
  super.key,
  required final Widget leading,
  required final String title,
  required final ManagementBotPresence presence,
  required final bool selected,
  required final VoidCallback? onTap,

  /// Null without anything to choose from.
  required final ValueChanged<Offset>? onMenu,

  /// What the title leaves out.
  final String tooltip = '',
  final bool busy = false,
  final bool pinned = false,
  final bool muted = false,
  final double indent = 0,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final menu = onMenu;
    final status = busy
        ? 'Opening'
        : switch (presence) {
            .idle => null,
            .working => 'Working',
            .needsYou => 'Needs You',
          };
    return HoverBuilder(
      builder: (context, hovered) => HoldForMenu(
        onMenu: menu,
        child: InkWell(
          borderRadius: .circular(AleraTokens.radiusMd),
          onTap: onTap,
          onSecondaryTapUp: menu == null
              ? null
              : (click) => menu(click.globalPosition),
          child: Ink(
            height: AleraWebTokens.menuRowHeight,
            padding: EdgeInsets.only(
              left: AleraTokens.space6 + indent,
              right: AleraTokens.space2,
            ),
            decoration: BoxDecoration(
              color: selected ? AleraTokens.accentSubtle : null,
              borderRadius: .circular(AleraTokens.radiusMd),
            ),
            child: Row(
              children: [
                leading,
                const SizedBox(width: AleraTokens.space8),
                Expanded(
                  child: Tooltip(
                    message: tooltip,
                    child: Text(
                      title,
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: text.bodyMedium?.copyWith(
                        color: muted
                            ? AleraTokens.foregroundFaint
                            : AleraTokens.foreground,
                      ),
                    ),
                  ),
                ),
                if (status != null)
                  Tr(
                    status,
                    style: text.labelSmall?.copyWith(
                      color: !busy && presence == .needsYou
                          ? AleraTokens.warning
                          : AleraTokens.foregroundMuted,
                    ),
                  ),
                if (pinned)
                  const Padding(
                    padding: EdgeInsets.symmetric(
                      horizontal: AleraTokens.space4,
                    ),
                    child: Icon(
                      LucideIcons.pin,
                      size: AleraTokens.iconSm,
                      color: AleraTokens.foregroundFaint,
                    ),
                  ),
                if (menu != null && (hovered || selected || isTouchDevice))
                  Builder(
                    builder: (button) => IconAction(
                      tooltip: 'More Actions',
                      icon: LucideIcons.ellipsis,
                      size: AleraTokens.space24,
                      iconSize: AleraWebTokens.iconMd,
                      onPressed: () {
                        final box = button.findRenderObject()! as RenderBox;
                        menu(box.localToGlobal(box.size.bottomLeft(.zero)));
                      },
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
