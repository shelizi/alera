import 'dart:ui';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/agent_status/application/agent_status_notifications.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/management_agent/application/management_room_notice.dart';
import 'package:flutter_test/flutter_test.dart';

const _chinese = AleraLocalizations(Locale('zh', 'TW'));

void main() {
  test('a finished Agent is told in the app language', () {
    final notification = composeAgentStatusNotifications(
      locations: <AgentStatusNotificationLocation>[
        AgentStatusNotificationLocation(
          entry: _done('session-1'),
          projectName: '專案',
          // Braces in a name are not filled in again.
          workspaceName: '修正 {project} 🎉',
        ),
      ],
      includeFinished: true,
      words: _chinese,
    )!;

    expect(notification.title, 'Claude Code 已完成');
    expect(notification.body, '專案 的工作區 修正 {project} 🎉');
  });

  test('a group of finished Agents is told in the app language', () {
    final notification = composeAgentStatusNotifications(
      locations: <AgentStatusNotificationLocation>[
        for (var i = 1; i <= 5; i++)
          AgentStatusNotificationLocation(
            entry: _done('session-$i'),
            workspaceName: '$i',
          ),
      ],
      includeFinished: true,
      words: _chinese,
    )!;

    expect(notification.title, '5 個 Agent 已完成');
    expect(notification.body, '1, 2, 3 等，另外 2 個');
  });

  test('a choice in the group chat is told in the app language', () {
    final notification = composeManagementRoomNotification(
      const ManagementRoomNotice(
        kind: .question,
        id: 'message-1',
        title: '',
        agentName: '組長',
        projectName: '',
      ),
      _chinese,
    );

    expect(notification.title, '組長 請你做選擇');
    expect(notification.body, '開啟群組聊天室');
  });

  test('every language has every notification sentence', () {
    const sentences = <String>[
      '{name} needs attention',
      '{name} finished',
      '{count} agents need attention',
      '{count} agents finished',
      '{count} agent updates',
      'Workspace {workspace} in {project}',
      'Workspace {workspace}',
      'Terminal {tab}',
      'Open Alera',
      '{names} and {count} more',
      '{name} did not start',
      '{name} stopped without a report',
      '{name} asks you to choose',
      '{name} is close to its limit for today',
      '{name} reached its limit for today',
      'Open the group chat',
      'PR #{number} checks failed',
      '{count} checks failed',
      '{names}, +{count} more',
    ];
    for (final locale in supportedAleraLocales.skip(1)) {
      for (final sentence in sentences) {
        expect(
          AleraLocalizations(locale).translate(sentence),
          isNot(sentence),
          reason: '$locale $sentence',
        );
      }
    }
  });
}

AgentStatusEntry _done(String session) => AgentStatusEntry(
  terminalSessionId: session,
  workspaceId: 'workspace-1',
  tabId: 'tab-1',
  agentType: .claude,
  state: .done,
  prompt: 'Run tests',
  updatedAt: DateTime.utc(2027),
  stateStartedAt: DateTime.utc(2027),
);
