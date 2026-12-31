import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:alera_mobile/src/features/management_agent/presentation/mobile_web_links.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  Future<void> press(
    WidgetTester tester,
    Future<bool> Function(Uri url) openUrl,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: MobileWebLinks(
            openUrl: openUrl,
            child: Builder(
              builder: (context) => TextButton(
                onPressed: () => ManagementWebLinks.open(
                  context,
                  'https://alera.test/a',
                  Offset.zero,
                ),
                child: const Text('link'),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('link'));
    await tester.pump();
  }

  const problem = 'Could not open the web page.';

  testWidgets('a link of a chat opens in the browser', (tester) async {
    final opened = <Uri>[];
    await press(tester, (url) async {
      opened.add(url);
      return true;
    });
    expect(opened, [Uri.parse('https://alera.test/a')]);
    expect(find.text(problem), findsNothing);
  });

  testWidgets('a browser that does not open is told', (tester) async {
    await press(tester, (_) async => false);
    expect(find.text(problem), findsOneWidget);
    await tester.pumpWidget(const SizedBox());
    await press(tester, (_) async => throw StateError('no browser'));
    expect(find.text(problem), findsOneWidget);
  });
}
