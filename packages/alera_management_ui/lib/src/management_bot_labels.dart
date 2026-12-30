import 'package:flutter/material.dart';

String managementBotProviderName(String? id) => switch (id) {
  'claude' => 'Claude Code',
  'codex' => 'Codex',
  'agy' => 'Antigravity',
  'devin' => 'Devin',
  'grok' => 'Grok',
  'pi' => 'Pi Agent',
  'vibe' => 'Mistral Vibe',
  _ => id ?? '',
};

/// The readable label for an avatar that is stored by its stable ID.
String managementBotAvatarName(String id) => switch (id) {
  'bot' => 'Bot',
  'rocket' => 'Rocket',
  'review' => 'Review',
  'bug' => 'Bug',
  'test' => 'Test',
  'docs' => 'Docs',
  'search' => 'Search',
  'shield' => 'Shield',
  'chart' => 'Chart',
  'idea' => 'Idea',
  'owl' => 'Owl',
  'pet' => 'Pet',
  _ => id,
};

/// How well an Agent is known to do as the lead of the group chat.
String managementLeadAgentNote(String id) =>
    id == 'claude' || id == 'codex' ? 'Recommended' : 'Not Fully Tested';

/// Pictures are stored by ID, so they can be redrawn without touching Bots.
const managementBotIcons = <String, IconData>{
  'bot': Icons.smart_toy_outlined,
  'rocket': Icons.rocket_launch_outlined,
  'review': Icons.rate_review_outlined,
  'bug': Icons.bug_report_outlined,
  'test': Icons.science_outlined,
  'docs': Icons.menu_book_outlined,
  'search': Icons.travel_explore,
  'shield': Icons.shield_outlined,
  'chart': Icons.insights,
  'idea': Icons.lightbulb_outline,
  'owl': Icons.nights_stay_outlined,
  'pet': Icons.pets_outlined,
};
