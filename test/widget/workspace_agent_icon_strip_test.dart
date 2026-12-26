import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/agent_status/presentation/agent_identity_icon.dart';
import 'package:alera/src/features/workbench/application/workspace_agent_run_groups.dart';
import 'package:alera/src/features/workbench/presentation/widgets/workspace_agent_group_glyph.dart';
import 'package:alera/src/features/workbench/presentation/widgets/workspace_agent_icon_strip.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('shows every agent and wraps to further lines', (tester) async {
    await _pumpStrip(tester, <WorkspaceAgentIconStripItem>[
      for (var index = 0; index < 23; index += 1) _item('agent-$index'),
    ]);

    expect(find.byType(AgentIdentityIcon), findsNWidgets(23));
    final lines = <double>{
      for (var index = 0; index < 23; index += 1)
        tester.getTopLeft(find.byKey(ValueKey<String>('agent-$index'))).dy,
    };
    expect(lines.length, greaterThan(2));
    expect(tester.takeException(), isNull);
  });

  testWidgets('badges every state except a viewed completion', (tester) async {
    await _pumpStrip(tester, <WorkspaceAgentIconStripItem>[
      for (final kind in WorkspaceAgentGroupKind.values)
        _item(kind.name, kind: kind),
      _item('no-status', kind: null),
    ]);

    expect(
      find.descendant(
        of: find.byKey(const ValueKey<String>('no-status')),
        matching: find.byType(WorkspaceAgentGroupGlyph),
      ),
      findsNothing,
    );

    for (final kind in WorkspaceAgentGroupKind.values) {
      expect(
        find.descendant(
          of: find.byKey(ValueKey<String>(kind.name)),
          matching: find.byType(WorkspaceAgentGroupGlyph),
        ),
        kind == WorkspaceAgentGroupKind.done ? findsNothing : findsOneWidget,
      );
    }
    final unread = tester.widget<Icon>(find.byIcon(AleraIcons.success));
    expect(unread.color, AleraTokens.warning);
  });

  testWidgets('routes clicks to the agent and the chevron to the toggle', (
    tester,
  ) async {
    final events = <String>[];
    await _pumpStrip(tester, <WorkspaceAgentIconStripItem>[
      _item('first', events: events),
      _item('second', events: events),
    ], onToggle: () => events.add('toggle'));

    await tester.tap(find.byKey(const ValueKey<String>('second')));
    await tester.tap(
      find.byKey(const ValueKey<String>('first')),
      buttons: kSecondaryMouseButton,
    );
    await tester.tap(find.byTooltip('Show Agent Runs'));

    expect(events, <String>['tap second', 'menu first', 'toggle']);
  });
}

WorkspaceAgentIconStripItem _item(
  String id, {
  WorkspaceAgentGroupKind? kind = WorkspaceAgentGroupKind.done,
  List<String>? events,
}) => WorkspaceAgentIconStripItem(
  id: id,
  agentType: AgentType.claude,
  kind: kind,
  active: false,
  tooltip: id,
  onTap: () => events?.add('tap $id'),
  onSecondaryTap: (_) => events?.add('menu $id'),
);

Future<void> _pumpStrip(
  WidgetTester tester,
  List<WorkspaceAgentIconStripItem> items, {
  VoidCallback? onToggle,
}) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: SizedBox(
          width: 240,
          child: WorkspaceAgentIconStrip(
            items: items,
            expanded: false,
            onToggle: onToggle ?? () {},
          ),
        ),
      ),
    ),
  );
  await tester.pump();
}
