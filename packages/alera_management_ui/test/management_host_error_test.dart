import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('known sentences keep their names and others stay', () {
    final words = managementHostErrorWords(
      'The program claude was not found on this computer.',
    )!;
    expect(words.$2, {'program': 'claude'});
    expect(managementHostErrorWords('Something else.'), isNull);
  });

  testWidgets('what the Host said is under Details', (tester) async {
    const raw = 'ACP setup timed out';
    await tester.pumpWidget(
      const MaterialApp(home: Scaffold(body: ManagementHostError(raw))),
    );
    expect(
      find.text('The Agent did not answer in time. Try again.'),
      findsOneWidget,
    );
    expect(find.text(raw), findsNothing);
    await tester.tap(find.text('Details'));
    await tester.pump();
    expect(find.text(raw), findsOneWidget);
  });
}
