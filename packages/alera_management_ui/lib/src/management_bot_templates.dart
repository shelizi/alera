/// Starting points for common jobs. Names and purposes are localized when
/// picked and stay fully editable before anything is created.
typedef ManagementBotTemplate = ({String avatar, String name, String purpose});

const managementBotTemplates = <ManagementBotTemplate>[
  (
    avatar: 'review',
    name: 'Code Reviewer',
    purpose: 'Review the changes I point you to. Look for bugs, missing tests and unclear code, and list what matters most first.',
  ),
  (
    avatar: 'bug',
    name: 'Bug Investigator',
    purpose: 'Reproduce the bug I describe, find its cause and suggest the smallest safe fix before changing anything.',
  ),
  (
    avatar: 'test',
    name: 'Test Writer',
    purpose: 'Find important behavior without tests and add focused ones that follow the style of the project.',
  ),
  (
    avatar: 'rocket',
    name: 'Release Helper',
    purpose: 'Summarize what changed since the last release, draft release notes and check that nothing is missing.',
  ),
  (
    avatar: 'docs',
    name: 'Docs Keeper',
    purpose: 'Compare the documentation with the current code and suggest updates where they no longer match.',
  ),
  (
    avatar: 'search',
    name: 'Research Assistant',
    purpose: 'Look into the questions I ask, compare options and answer with a short recommendation and its sources.',
  ),
];
