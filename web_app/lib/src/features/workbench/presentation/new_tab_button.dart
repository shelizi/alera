import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// Opens a plain terminal or one running an Agent.
class const NewTabButton({
  super.key,
  required final String runtimeId,
  required final bool enabled,
  required final VoidCallback onTerminal,
  required final ValueChanged<MobileAgentTerminalChoice> onAgent,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final agents = ref.watch(agentChoicesProvider(runtimeId)).value;
    return MenuAnchor(
      menuChildren: [
        MenuItemButton(
          leadingIcon: const Icon(
            LucideIcons.squareTerminal,
            size: AleraTokens.space16,
          ),
          onPressed: onTerminal,
          child: const Tr('New Terminal'),
        ),
        for (final choices in [agents?.installed, agents?.profiles])
          if (choices != null && choices.isNotEmpty) ...[
            const Divider(height: 1),
            for (final choice in choices)
              MenuItemButton(
                leadingIcon: AgentIdentityIcon(
                  agentType: choice.agentType,
                  size: AleraTokens.space16,
                  showTooltip: false,
                  assetPackage: 'alera_mobile',
                ),
                onPressed: () => onAgent(choice),
                child: Text(choice.name),
              ),
          ],
      ],
      builder: (_, menu, _) => IconAction(
        tooltip: 'New Tab',
        icon: LucideIcons.plus,
        size: AleraWebTokens.stripButtonSize,
        onPressed: enabled
            ? () => menu.isOpen ? menu.close() : menu.open()
            : null,
      ),
    );
  }
}
