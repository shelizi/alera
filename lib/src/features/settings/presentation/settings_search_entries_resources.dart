import 'package:alera/src/features/settings/presentation/settings_sections.dart';

// Search entries for the Resources nav group: the master-detail panes that
// manage declared entities rather than plain preferences.

const List<SettingsSearchEntry> projectSearchEntries = <SettingsSearchEntry>[
  SettingsSearchEntry(
    title: 'Project Worktree Setup',
    description:
        'Configure copy rules, setup commands, and new workspace prompts.',
    keywords: <String>[
      'project',
      'repo',
      'worktree',
      'workspace',
      'copy',
      'setup',
      'prompt',
      'append',
      'agent instructions',
      'new workspace',
      'alera.toml',
    ],
  ),
];

const List<SettingsSearchEntry> remoteHostSearchEntries = <SettingsSearchEntry>[
  SettingsSearchEntry(
    title: 'Remote Hosts',
    description: 'Manage SSH targets and remote runtime bootstrap.',
    keywords: <String>['ssh', 'remote', 'host', 'runtime', 'bootstrap'],
  ),
];

const List<SettingsSearchEntry> agentProfileSearchEntries =
    <SettingsSearchEntry>[
      SettingsSearchEntry(
        title: 'Agent Profiles',
        description:
            'Declare the agents and launch commands orchestration may '
            'dispatch to.',
        keywords: <String>[
          'agent',
          'profile',
          'catalog',
          'orchestration',
          'adapter',
          'command',
          'model',
          'quota group',
          'fallback',
        ],
      ),
    ];

const List<SettingsSearchEntry> mobileDeviceSearchEntries =
    <SettingsSearchEntry>[
      SettingsSearchEntry(
        title: 'Mobile Gateway',
        description: 'Enable and configure the mobile companion gateway.',
        keywords: <String>[
          'mobile',
          'gateway',
          'bind',
          'port',
          'enable',
          'wss',
          'endpoint',
          'tailscale',
          'tailnet',
          'netbird',
          'dns',
          'fqdn',
          'interface',
          'self-hosted',
          'private overlay',
          'vpn',
          'remote',
        ],
        groupId: 'gateway',
      ),
      SettingsSearchEntry(
        title: 'Link Mobile Device',
        description: 'Generate a pairing QR for the mobile companion app.',
        keywords: <String>[
          'qr',
          'pair',
          'pairing',
          'scan',
          'phone',
          'companion',
          'link',
        ],
        groupId: 'pairing',
      ),
      SettingsSearchEntry(
        title: 'Paired Devices',
        description: 'Rename, revoke, or delete paired mobile devices.',
        keywords: <String>['revoke', 'rename', 'delete', 'device', 'token'],
        groupId: 'devices',
      ),
    ];

const List<SettingsSearchEntry> peerAccessSearchEntries = <SettingsSearchEntry>[
  SettingsSearchEntry(
    title: 'Computers You Can Give Work To',
    description: 'Pair with another computer of your account.',
    keywords: <String>['pair', 'connect', 'computer', 'digits', 'cross host'],
    groupId: 'hosts',
  ),
  SettingsSearchEntry(
    title: 'Access From Other Computers',
    description: 'Accept work from other Alera computers on your account.',
    keywords: <String>[
      'peer',
      'other computers',
      'cross host',
      'dispatch',
      'projects',
      'limits',
      'relay',
    ],
    groupId: 'access',
  ),
  SettingsSearchEntry(
    title: 'Allowed Agents',
    description: 'Choose which agent profiles other computers can run.',
    keywords: <String>['agent', 'profile', 'risk', 'permission', 'consent'],
    groupId: 'agents',
  ),
  SettingsSearchEntry(
    title: 'Pairing Requests',
    description: 'Review incoming six-digit verification codes.',
    keywords: <String>['pair', 'code', 'approve', 'refuse'],
    groupId: 'pairing',
  ),
  SettingsSearchEntry(
    title: 'Approved Computers',
    description: 'Limit, revoke, or forget computers allowed to dispatch work.',
    keywords: <String>['source', 'revoke', 'forget', 'limit', 'key'],
    groupId: 'sources',
  ),
  SettingsSearchEntry(
    title: 'Recent Activity',
    description: 'View 90-day metadata-only peer access history.',
    keywords: <String>['audit', 'log', 'history', 'activity'],
    groupId: 'audit',
  ),
];

const List<SettingsSearchEntry> externalAgentSearchEntries =
    <SettingsSearchEntry>[
      SettingsSearchEntry(
        title: 'External Agents',
        description: 'Agents outside this computer, such as Dot.',
        keywords: <String>['dot', 'chatgpt', 'mcp', 'external', 'connect'],
        groupId: 'external',
      ),
      SettingsSearchEntry(
        title: 'Shared Projects',
        description: 'No project is shared until you choose it here.',
        keywords: <String>['project', 'read only', 'write', 'permission'],
        groupId: 'projects',
      ),
      SettingsSearchEntry(
        title: 'Slack Wake And Notices',
        keywords: <String>['slack', 'token', 'webhook', 'notice', 'wake'],
        groupId: 'slack',
      ),
    ];
