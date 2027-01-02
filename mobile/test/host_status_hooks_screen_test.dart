import 'package:alera_mobile/src/features/settings/domain/portable_host_settings.dart';
import 'package:alera_mobile/src/features/settings/presentation/host_status_hooks_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('one row counts the status hooks that are on', (tester) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(
          body: HostStatusHooksTile(
            hostId: 'host',
            hooks: <String, bool>{'codex': true, 'claude': true, 'fx': false},
          ),
        ),
      ),
    );
    expect(
      find.text('Status Hooks (2/${supportedAgentHooks.length} On)'),
      findsOneWidget,
    );
    expect(find.byType(SwitchListTile), findsNothing);
  });
}
