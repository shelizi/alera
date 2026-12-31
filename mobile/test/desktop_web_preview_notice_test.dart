import 'package:alera_mobile/src/features/terminal/presentation/desktop_web_preview_notice.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('a page of the desktop shows its name and where to view it', (
    tester,
  ) async {
    await tester.pumpWidget(
      const MaterialApp(
        home: Scaffold(body: DesktopWebPreviewNotice(title: 'index.html')),
      ),
    );
    expect(find.text('index.html'), findsOneWidget);
    expect(find.text('View this preview on your computer.'), findsOneWidget);
  });
}
