import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera_management_ui/management_bots.dart';
import 'package:flutter/material.dart';

const _colors = <String, Color>{
  'bot': AleraTokens.info,
  'rocket': AleraTokens.warning,
  'review': AleraTokens.done,
  'bug': AleraTokens.error,
  'test': AleraTokens.success,
  'docs': AleraTokens.syntaxFunction,
  'search': AleraTokens.syntaxOperator,
  'shield': AleraTokens.syntaxLiteral,
  'chart': AleraTokens.syntaxKeyword,
  'idea': AleraTokens.syntaxVariable,
  'owl': AleraTokens.info,
  'pet': AleraTokens.success,
};

class ManagementBotAvatar extends StatelessWidget {
  const ManagementBotAvatar({
    super.key,
    required this.picture,
    this.presence = ManagementBotPresence.idle,
    this.size = AleraTokens.space20,
    this.muted = false,
  });

  final String? picture;
  final ManagementBotPresence presence;
  final double size;
  final bool muted;

  @override
  Widget build(BuildContext context) {
    final icon = managementBotIcons[picture] ?? managementBotIcons['bot']!;
    final color = muted
        ? AleraTokens.foregroundFaint
        : _colors[picture] ?? AleraTokens.info;
    // Still dots on purpose: an animated one would redraw the window for as
    // long as any Bot works.
    final dot = switch (presence) {
      ManagementBotPresence.idle => null,
      ManagementBotPresence.working => AleraTokens.success,
      ManagementBotPresence.needsYou => AleraTokens.warning,
    };
    return SizedBox.square(
      dimension: size,
      child: Stack(
        clipBehavior: Clip.none,
        children: [
          Container(
            alignment: Alignment.center,
            decoration: BoxDecoration(
              color: color.withValues(alpha: 0.16),
              borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
            ),
            child: Icon(icon, size: size * 0.66, color: color),
          ),
          if (dot != null)
            Positioned(
              right: -AleraTokens.space2,
              bottom: -AleraTokens.space2,
              child: Container(
                width: AleraTokens.space8,
                height: AleraTokens.space8,
                decoration: BoxDecoration(
                  color: dot,
                  shape: BoxShape.circle,
                  border: Border.all(
                    color: AleraTokens.surfaceVariant,
                    width: AleraTokens.strokeThin,
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}
