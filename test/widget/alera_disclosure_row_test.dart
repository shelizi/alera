import 'package:alera/src/design_system/layout/alera_disclosure_row.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  Widget host({bool expand = false, bool trailingValue = false}) => MaterialApp(
    home: Scaffold(
      body: AleraDisclosureRow(
        title: 'Codex',
        summary: 'Used up',
        needsAttention: true,
        expand: expand,
        trailing: <Widget>[Switch(value: trailingValue, onChanged: (_) {})],
        children: const <Widget>[TextField()],
      ),
    ),
  );

  testWidgets('shows the summary while closed and keeps unsaved text', (
    tester,
  ) async {
    await tester.pumpWidget(host());

    expect(find.text('Used up'), findsOneWidget);
    expect(find.byType(TextField), findsNothing);

    await tester.tap(find.text('Codex'));
    await tester.pump();
    await tester.enterText(find.byType(TextField), 'typed');
    await tester.tap(find.text('Codex'));
    await tester.pump();
    expect(find.byType(TextField), findsNothing);

    await tester.tap(find.text('Codex'));
    await tester.pump();
    expect(find.text('typed'), findsOneWidget);
  });

  testWidgets('the trailing control does not open the row', (tester) async {
    await tester.pumpWidget(host());

    await tester.tap(find.byType(Switch));
    await tester.pump();

    expect(find.byType(TextField), findsNothing);
  });

  testWidgets('opens when asked to expand', (tester) async {
    await tester.pumpWidget(host());
    await tester.pumpWidget(host(expand: true));

    expect(find.byType(TextField), findsOneWidget);
  });
}
