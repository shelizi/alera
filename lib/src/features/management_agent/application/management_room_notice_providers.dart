import 'dart:async';
import 'dart:ui';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/agent_status/application/agent_status_notification_activation_service.dart';
import 'package:alera/src/features/agent_status/application/agent_status_providers.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs.dart';
import 'package:alera/src/features/management_agent/application/management_bot_tabs_store.dart';
import 'package:alera/src/features/management_agent/application/management_room_notice.dart';
import 'package:alera/src/features/settings/application/settings_controller.dart';
import 'package:alera/src/features/workbench/application/global_agent_dashboard_navigation.dart';
import 'package:alera/src/features/workbench/application/workbench_controller.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'management_room_notice_providers.g.dart';

final _log = Logger('AleraRoomNotices');

/// Shows what the group chat has to tell as desktop notifications, under the
/// setting for those of Agents. Selecting one opens the group chat.
@Riverpod(keepAlive: true)
void managementRoomNoticeCoordinator(Ref ref) {
  final presenter = ref.watch(agentStatusNotificationPresenterProvider);
  final window = ref.watch(agentStatusNotificationWindowActivatorProvider);
  final host = ref.watch(runtimeHostClientProvider);
  void failed(Object error, StackTrace _) =>
      _log.warning('A group chat notice was not shown: ${error.runtimeType}');

  final selections = AgentStatusNotificationActivationQueue(
    isReady: () => ref.read(workbenchControllerProvider).bootstrapped,
    activate: (payload) async {
      await window.showAndFocus();
      if (!ref.mounted) return;
      ref.read(globalAgentDashboardNavigationProvider.notifier).close();
      final tabs = ref.read(managementBotTabsProvider.notifier);
      if (managementRoomNotificationWork(payload) case final work?) {
        tabs.pageMemory.wantMessage('work:$work');
        tabs.showRoom('');
      }
      tabs.open(ManagementBotTab.roomId);
    },
  );
  Future<void>? initializing;
  Future<void> initialize() => initializing ??= presenter.initialize(
    onSelected: (payload) {
      if (ref.mounted && isManagementRoomNotification(payload)) {
        unawaited(selections.handle(payload).catchError(failed));
      }
    },
  );
  final enabled = settingsControllerProvider.select(
    (settings) => settings.agents.agentStatusNotificationsEnabled,
  );
  if (ref.read(enabled)) unawaited(initialize().catchError(failed));
  ref.listen(enabled, (_, next) {
    if (next) unawaited(initialize().catchError(failed));
  });
  ref.listen(
    workbenchControllerProvider.select((state) => state.bootstrapped),
    (_, next) {
      if (next) unawaited(selections.flushIfReady().catchError(failed));
    },
  );

  // The Host may tell the same again after a reconnect.
  final shown = <String>{};
  final subscription = host.runtimeEvents.listen((event) {
    if (event.name != 'roomNotice' || !ref.read(enabled)) return;
    final notice = ManagementRoomNotice.fromEvent(event.payload);
    if (notice == null || !shown.add(notice.key)) return;
    if (shown.length > 256) shown.remove(shown.first);
    unawaited(
      initialize()
          .then(
            (_) => presenter.show(
              composeManagementRoomNotification(
                notice,
                AleraLocalizations(
                  resolveAleraLocale(
                    ref.read(settingsControllerProvider).general.language,
                    PlatformDispatcher.instance.locale,
                  ),
                ),
              ),
            ),
          )
          .catchError(failed),
    );
  });
  ref.onDispose(subscription.cancel);
}
