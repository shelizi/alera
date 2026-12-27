import 'dart:async';

import 'package:alera/src/features/agent_status/application/agent_status_notifications.dart';
import 'package:alera/src/features/agent_status/application/agent_status_notification_activation_service.dart';
import 'package:alera/src/features/agent_status/application/agent_status_providers.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs_store.dart';
import 'package:alera/src/features/management_agent/application/management_room_notice.dart';
import 'package:alera/src/features/management_agent/application/management_room_notice_providers.dart';
import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/workbench/application/global_agent_dashboard_navigation.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/features/workbench/application/workbench_state.dart';
import 'package:alera/src/features/workbench/infra/terminal_host/terminal_host_client_models.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

final class _Presenter implements AgentStatusNotificationPresenter {
  final shown = <AgentStatusNotification>[];
  final selected = <AgentStatusNotificationSelectionHandler>[];

  @override
  Future<void> initialize({
    required AgentStatusNotificationSelectionHandler onSelected,
  }) async => selected.add(onSelected);

  @override
  Future<void> show(AgentStatusNotification notification) async =>
      shown.add(notification);
}

final class _Window implements AgentNotificationWindowActivator {
  var shown = 0;
  @override
  Future<void> showAndFocus() async => shown++;
}

final class _Tabs implements ManagementBotTabsRepository {
  @override
  Future<ManagementBotTabsRecord> load() async =>
      (tabs: const <ManagementBotTab>[], activeId: null);
  @override
  Future<void> save(ManagementBotTabsRecord record) async {}
}

final class _Host implements RuntimeHostClient {
  final events = StreamController<RuntimeHostEvent>.broadcast(sync: true);
  @override
  Stream<RuntimeHostEvent> get runtimeEvents => events.stream;
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

Map<String, Object?> _notice(String kind, [String id = 'one']) => {
  'kind': kind,
  'id': id,
  'title': 'Fix the build',
  'agentName': 'Codex',
  'projectId': 'app',
  'projectName': 'App',
};

void main() {
  for (final enabled in [true, false]) {
    test('notices are shown when notifications are $enabled', () async {
      final host = _Host();
      final presenter = _Presenter();
      final window = _Window();
      final container = ProviderContainer(
        overrides: [
          runtimeHostClientProvider.overrideWithValue(host),
          managementBotTabsRepositoryProvider.overrideWithValue(_Tabs()),
          agentStatusNotificationPresenterProvider.overrideWithValue(presenter),
          agentStatusNotificationWindowActivatorProvider.overrideWithValue(
            window,
          ),
          workbenchControllerProvider.overrideWithValue(
            const WorkbenchState(bootstrapped: true),
          ),
          settingsControllerProvider.overrideWithValue(
            AleraSettings.defaults.copyWith(
              agents: AleraSettings.defaults.agents.copyWith(
                agentStatusNotificationsEnabled: enabled,
              ),
            ),
          ),
        ],
      );
      addTearDown(container.dispose);
      container.read(managementRoomNoticeCoordinatorProvider);
      for (final notice in [
        _notice('failed'),
        _notice('failed'),
        _notice('lost'),
        _notice('question', 'two'),
        _notice('newer'),
      ]) {
        host.events.add(RuntimeHostEvent('roomNotice', notice));
      }
      host.events.add(const RuntimeHostEvent('roomsChanged', {}));
      await pumpEventQueue();
      if (!enabled) {
        expect(presenter.shown, isEmpty);
        expect(presenter.selected, isEmpty);
        return;
      }
      expect(presenter.shown.map((notification) => notification.title), [
        'Codex did not start',
        'Codex stopped without a report',
        'Codex asks you to choose',
      ]);
      expect(presenter.shown.first.body, 'App · Fix the build');
      expect(
        presenter.shown.map((notification) => notification.id).toSet(),
        hasLength(3),
      );

      // Those of others are left alone.
      container.read(globalAgentDashboardNavigationProvider.notifier).open();
      presenter.selected.single('{"kind":"pullRequestChecksFailed"}');
      presenter.selected.single('broken');
      await pumpEventQueue();
      expect(window.shown, 0);
      presenter.selected.single(presenter.shown.last.payload);
      await pumpEventQueue();
      expect(window.shown, 1);
      expect(container.read(globalAgentDashboardNavigationProvider), isFalse);
      final tabs = container.read(managementBotTabsProvider);
      expect((tabs.activeId, tabs.visible), (ManagementBotTab.roomId, true));
    });
  }

  test('the connection passes notices on', () {
    expect(runtimeHostEventNames, contains('roomNotice'));
  });

  test('a notice without names still says where to look', () {
    final notice = ManagementRoomNotice.fromEvent({'kind': 'lost', 'id': 'x'});
    final shown = composeManagementRoomNotification(notice!);
    expect(shown.title, 'Agent stopped without a report');
    expect(shown.body, 'Open the group chat');
    // The other listeners do not take it for theirs.
    expect(decodeAgentStatusNotificationPayload(shown.payload), isNull);
    expect(ManagementRoomNotice.fromEvent({'kind': 'lost'}), isNull);
  });
}
