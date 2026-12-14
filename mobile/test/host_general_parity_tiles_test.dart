import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:alera_mobile/src/features/settings/presentation/host_general_parity_tiles.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets(
    'archive policy supports cancellation, validation and disabled value',
    (tester) async {
      final changes = <int>[];
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: HostAutoArchiveTile(days: 30, onChanged: changes.add),
          ),
        ),
      );
      await tester.tap(find.text('30 days'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField), '366');
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(find.text('Enter a whole number from 0 to 365.'), findsOneWidget);
      expect(changes, isEmpty);
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(changes, isEmpty);
      await tester.tap(find.text('30 days'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField), '0');
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(changes, [0]);
    },
  );

  testWidgets(
    'default profile lazily loads exact Host IDs, distinguishes clear and cancel',
    (tester) async {
      final changes = <String?>[];
      var loads = 0;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: HostDefaultAgentProfileTile(
              profileId: 'a',
              loadProfiles: () async {
                loads++;
                return const [
                  AgentProfileSummary(
                    id: 'a',
                    name: 'Codex Profile',
                    agentType: 'codex',
                  ),
                  AgentProfileSummary(
                    id: 'b',
                    name: 'Claude Profile',
                    agentType: 'claude',
                  ),
                ];
              },
              onChanged: changes.add,
            ),
          ),
        ),
      );
      expect(loads, 0);
      await tester.tap(find.text('Default Agent Profile'));
      await tester.pumpAndSettle();
      expect(loads, 1);
      expect(
        tester
            .widget<ListTile>(
              find.ancestor(
                of: find.text('Codex Profile'),
                matching: find.byType(ListTile),
              ),
            )
            .selected,
        isTrue,
      );
      await tester.tap(find.text('Cancel'));
      await tester.pumpAndSettle();
      expect(changes, isEmpty);
      await tester.tap(find.text('Default Agent Profile'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Claude Profile'));
      await tester.pumpAndSettle();
      expect(changes, ['b']);
      await tester.tap(find.text('Default Agent Profile'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('No default'));
      await tester.pumpAndSettle();
      expect(changes, ['b', null]);
      expect(loads, 3);
    },
  );
}
