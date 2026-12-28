import 'dart:convert';
import 'dart:ui';

import 'package:alera_web/src/app/localization/web_language.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/features/workbench/application/agent_activity.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/domain/agent_alert.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'agent_alerts.g.dart';

/// `main` supplies the browser's, which only compiles for the web.
@Riverpod(keepAlive: true)
AgentAlertPort agentAlertPort(Ref ref) =>
    throw UnimplementedError('Override agentAlertPortProvider.');

/// Which alerts this browser shows. Kept for the next visit.
@Riverpod(keepAlive: true)
class AgentAlertChoices extends _$AgentAlertChoices {
  @override
  AgentAlertChoice build() {
    final port = ref.watch(agentAlertPortProvider);
    final saved = port.readChoice();
    // The user can take the permission back in the browser's settings.
    if (saved == null || !port.isAllowed) return const .new();
    try {
      return .fromJson(jsonDecode(saved) as Map<String, Object?>);
    } on Object {
      return const .new();
    }
  }

  /// False when the browser does not let this page show alerts.
  Future<bool> choose(AgentAlertChoice choice) async {
    final port = ref.read(agentAlertPortProvider);
    final wanted = choice.needsYou || choice.finished;
    if (wanted && !port.isAllowed && !await port.requestPermission()) {
      return false;
    }
    if (!ref.mounted) return false;
    state = choice;
    port.writeChoice(jsonEncode(choice.toJson()));
    return true;
  }
}

extension TranslateAlerts on Ref {
  /// An alert is shown outside of any widget.
  String translateAlert(
    String source, [
    Map<String, Object?> values = const {},
  ]) => translateWeb(
    resolveWebLocale(
      read(webLanguageProvider),
      PlatformDispatcher.instance.locales,
    ),
    source,
    values,
  );
}

/// Tells the user about the Agents of one Host while they look elsewhere. Its
/// state is the terminal whose alert was clicked last.
@riverpod
class AgentAlerts extends _$AgentAlerts {
  @override
  AgentTabAddress? build(String runtimeId) {
    final port = ref.watch(agentAlertPortProvider);
    final tracker = AgentAlertTracker(DateTime.now);
    ref
      ..listen(agentAttentionCountProvider(runtimeId), (_, count) {
        port.showCount(count);
      }, fireImmediately: true)
      ..listen(agentFeedProvider(runtimeId), (_, rows) {
        if (ref.read(hostCatalogProvider(runtimeId)).value == null) return;
        final due = tracker.look(rows, ref.read(agentAlertChoicesProvider));
        if (port.isWatched) return;
        for (final row in due) {
          final alert = AgentAlert.of(row, ref.translateAlert);
          port.show(
            alert,
            onOpen: () {
              if (ref.mounted) state = alert.address;
            },
          );
        }
      }, fireImmediately: true)
      ..onDispose(() => port.showCount(0));
    return null;
  }

  @override
  bool updateShouldNotify(AgentTabAddress? previous, AgentTabAddress? next) =>
      // The same alert can be clicked again.
      next != null;
}
