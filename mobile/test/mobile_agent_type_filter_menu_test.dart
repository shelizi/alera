import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_agent_type_filter_menu.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('checks several types on a narrow screen with large text', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(360, 640);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    final filter = AgentTypeFilterController(initial: {'gone'});
    addTearDown(filter.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: MediaQuery(
          data: const MediaQueryData(
            size: Size(360, 640),
            textScaler: TextScaler.linear(2),
          ),
          child: Scaffold(
            body: ListenableBuilder(
              listenable: filter,
              builder: (context, _) => MobileAgentTypeFilterMenu(
                options: buildAgentTypeFilterOptions(
                  rawTypes: const ['claude', 'codex'],
                  selected: filter.selected,
                  labelForKey: (key) => 'A long Agent name of $key',
                ),
                onToggle: filter.toggle,
                onClear: filter.clear,
                agentIcon: (_, size) => Icon(Icons.circle, size: size),
                keyPrefix: 'types',
                allAgentsLabel: 'All Agents',
                allLabel: 'All',
                countLabel: (count) => '$count Agent Types',
              ),
            ),
          ),
        ),
      ),
    );
    final trigger = find.byKey(const ValueKey('types-menu'));
    expect(tester.getSize(trigger).height, greaterThanOrEqualTo(48));
    await tester.tap(trigger);
    await tester.pumpAndSettle();

    // A selected type with nothing to show can still be unchecked.
    expect(find.text('A long Agent name of gone (0)'), findsOneWidget);
    final claude = find.byKey(const ValueKey('types-claude'));
    expect(tester.getSize(claude).height, greaterThanOrEqualTo(48));
    await tester.tap(claude);
    await tester.pumpAndSettle();
    expect(filter.selected, {'gone', 'claude'});
    expect(find.text('2 Agent Types'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('types-codex')));
    await tester.pumpAndSettle();
    expect(filter.selected, {'gone', 'claude', 'codex'});
    expect(tester.takeException(), isNull);

    await tester.tap(find.byKey(const ValueKey('types-clear')));
    await tester.pumpAndSettle();
    expect(filter.selected, isEmpty);
    expect(find.text('All Agents'), findsOneWidget);
    expect(claude, findsNothing);
  });

  test('the labels of the dropdown are translated', () {
    for (final (locale, all, count) in const [
      (Locale('zh', 'TW'), '所有 Agent', '2 種 Agent'),
      (Locale('zh', 'CN'), '所有 Agent', '2 种 Agent'),
      (Locale('ja'), 'すべての Agent', 'Agent 2 種類'),
      (Locale('en'), 'All Agents', '2 Agent Types'),
    ]) {
      expect(translateMobile(locale, 'All Agents'), all);
      expect(
        translateMobile(locale, '{count} Agent Types', {'count': 2}),
        count,
      );
    }
  });
}
