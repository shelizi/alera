import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_language.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/features/workbench/application/agent_activity.dart';
import 'package:alera_web/src/features/workbench/application/agent_alerts.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:alera_web/src/features/workbench/domain/agent_alert.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_riverpod/misc.dart';
import 'package:flutter_test/flutter_test.dart';

import 'sidebar_fixture.dart';

class _Port implements AgentAlertPort {
  final shown = <(AgentAlert, void Function())>[];
  String? choice;
  int count = 0;
  bool allows = true;
  @override
  bool isWatched = false;
  @override
  bool isAllowed = false;
  @override
  String? readChoice() => choice;
  @override
  void writeChoice(String value) => choice = value;
  @override
  Future<bool> requestPermission() async => isAllowed = allows;
  @override
  void showCount(int value) => count = value;
  @override
  bool show(AgentAlert alert, {required void Function() onOpen}) {
    shown.add((alert, onOpen));
    return true;
  }
}

MobileAgentFeedRow _row(
  MobileAgentFeedGroup group,
  int at, {
  String tab = 'tab',
  bool interrupted = false,
  bool ended = false,
  int? readAt,
}) => .new(
  group: group,
  workspace: workspace('fix'),
  projectName: 'alera',
  tabId: tab,
  agentType: 'claude',
  title: 'A secret prompt',
  text: 'A secret answer',
  at: at,
  unread: readAt == null || readAt < at,
  interrupted: interrupted,
  presence: ended ? null : agent(tab, 'fix'),
  entry: readAt == null
      ? null
      : .new(
          tabId: tab,
          sessionId: tab,
          agentType: 'claude',
          finishedAt: at,
          readAt: readAt,
        ),
);

void main() {
  const both = AgentAlertChoice(needsYou: true, finished: true);
  late DateTime now;
  late AgentAlertTracker tracker;
  setUp(() {
    now = .utc(2026);
    tracker = AgentAlertTracker(() => now);
  });

  test('only what happens after the first look is reported', () {
    final waiting = _row(.needsYou, 1);
    expect(tracker.look([waiting], both), isEmpty);
    expect(tracker.look([waiting], both), isEmpty);
    expect(tracker.look([_row(.working, 2)], both), isEmpty);
    final finished = _row(.finished, 3);
    expect(tracker.look([finished], both), [finished]);
    // The list is empty for a moment while the Host reconnects.
    expect(tracker.look(const [], both), isEmpty);
    expect(tracker.look([finished], both), isEmpty);
  });

  test('repeated questions within a minute are one alert', () {
    tracker.look(const [], both);
    expect(tracker.look([_row(.needsYou, 1)], both), hasLength(1));
    expect(tracker.look([_row(.needsYou, 2)], both), isEmpty);
    now = now.add(AgentAlertTracker.cooldown);
    expect(tracker.look([_row(.needsYou, 3)], both), hasLength(1));
  });

  test('results nobody has to look at are not reported', () {
    tracker.look(const [], both);
    expect(
      tracker.look([
        _row(.finished, 1, tab: 'a', interrupted: true),
        _row(.finished, 1, tab: 'b', ended: true),
        _row(.finished, 1, tab: 'c', readAt: 1),
      ], both),
      isEmpty,
    );
    expect(
      tracker
          .look([
            _row(.finished, 1, tab: 'd'),
            _row(.needsYou, 1, tab: 'e'),
          ], const .new(needsYou: true))
          .single
          .tabId,
      'e',
    );
  });

  test('an alert says where, but not what', () {
    final alert = AgentAlert.of(
      _row(.needsYou, 1),
      (source, [values = const {}]) =>
          translateWeb(const Locale('en'), source, values),
    );
    expect(alert.title, 'Claude Code needs attention');
    expect(alert.body, 'Workspace fix in alera');
  });

  testWidgets('a hidden page still counts and reports', (tester) async {
    final port = _Port();
    var agents = [agent('tab', 'fix')];
    final container = ProviderContainer(
      overrides: <Override>[
        agentAlertPortProvider.overrideWithValue(port),
        webLanguageProvider.overrideWithBuild((_, _) => .english),
        agentActivityProvider.overrideWithBuild((_, _) async => null),
        hostCatalogProvider.overrideWith(
          (_, _) async => HostCatalog(
            projects: [project('alera')],
            workspaces: [workspace('fix')],
            agents: agents,
          ),
        ),
      ],
    );
    addTearDown(container.dispose);
    AgentTabAddress? opened;
    await tester.pumpWidget(
      UncontrolledProviderScope(
        container: container,
        child: Consumer(
          builder: (_, ref, _) {
            ref.listen(
              agentAlertsProvider(fixtureHost),
              (_, clicked) => opened = clicked,
            );
            return const SizedBox();
          },
        ),
      ),
    );
    await tester.pump();
    final choices = container.read(agentAlertChoicesProvider.notifier);
    port.allows = false;
    expect(await choices.choose(both), isFalse);
    expect(container.read(agentAlertChoicesProvider).needsYou, isFalse);
    port.allows = true;
    expect(await choices.choose(both), isTrue);

    // Time passes without a frame, as in a hidden tab.
    Future<void> change(String state) async {
      agents = [agent('tab', 'fix', state: state)];
      container.invalidate(hostCatalogProvider);
      for (var step = 0; step < 5; step++) {
        await tester.binding.delayed(const Duration(milliseconds: 100));
      }
    }

    await change('waiting');
    expect(port.count, 1);
    expect(port.shown.single.$1.address, (workspaceId: 'fix', tabId: 'tab'));
    port.shown.single.$2();
    await tester.pump();
    expect(opened, (workspaceId: 'fix', tabId: 'tab'));

    port.isWatched = true;
    await change('done');
    expect(port.shown, hasLength(1));

    await tester.pumpWidget(
      UncontrolledProviderScope(container: container, child: const SizedBox()),
    );
    await tester.pump(const Duration(seconds: 1));
    expect(port.count, 0);
  });
}
