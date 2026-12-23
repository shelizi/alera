import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/management_agent/application/management_bot_listing.dart';
import 'package:flutter/material.dart';

typedef ManagementBotPicture = ({IconData icon, Color color});

/// Stored by ID, so pictures can be redrawn without touching saved Bots.
const managementBotPictures = <String, ManagementBotPicture>{
  'bot': (icon: Icons.smart_toy_outlined, color: AleraTokens.info),
  'rocket': (icon: Icons.rocket_launch_outlined, color: AleraTokens.warning),
  'review': (icon: Icons.rate_review_outlined, color: AleraTokens.done),
  'bug': (icon: Icons.bug_report_outlined, color: AleraTokens.error),
  'test': (icon: Icons.science_outlined, color: AleraTokens.success),
  'docs': (icon: Icons.menu_book_outlined, color: AleraTokens.syntaxFunction),
  'search': (icon: Icons.travel_explore, color: AleraTokens.syntaxOperator),
  'shield': (icon: Icons.shield_outlined, color: AleraTokens.syntaxLiteral),
  'chart': (icon: Icons.insights, color: AleraTokens.syntaxKeyword),
  'idea': (icon: Icons.lightbulb_outline, color: AleraTokens.syntaxVariable),
  'owl': (icon: Icons.nights_stay_outlined, color: AleraTokens.info),
  'pet': (icon: Icons.pets_outlined, color: AleraTokens.success),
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
    final choice =
        managementBotPictures[picture] ?? managementBotPictures['bot']!;
    final color = muted ? AleraTokens.foregroundFaint : choice.color;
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
            child: Icon(choice.icon, size: size * 0.66, color: color),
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
