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
