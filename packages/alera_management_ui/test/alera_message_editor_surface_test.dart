import 'package:alera_management_ui/alera_shared_surfaces.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  testWidgets('save conflicts keep the edited message and notices visible', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        home: AleraMessageEditorSurface(
          text: 'Original',
          restartsHistory: true,
          attachmentCount: 2,
          attachmentNotice: '2 attachments will be preserved.',
          restartNotice:
              'Files and actions already performed are not undone.',
          title: 'Edit Message',
          messageLabel: 'Message',
          cancelLabel: 'Cancel',
          savingLabel: 'Saving',
          saveMessageLabel: 'Save Message',
          saveAndRestartLabel: 'Save And Restart',
          textResolver: (_, value) => value,
          saveErrorMessage:
              'The message could not be saved. Your edit is still here.',
          errorColor: Colors.red,
          restartNoticeSpacing: 12,
          errorSpacing: 8,
          onSave: (_) async => 'The message changed on another client.',
        ),
      ),
    );

    await tester.enterText(find.byType(TextField), 'My correction');
    await tester.tap(find.text('Save And Restart'));
    await tester.pumpAndSettle();

    expect(find.text('My correction'), findsOneWidget);
    expect(find.text('The message changed on another client.'), findsOneWidget);
    expect(
      find.text('Files and actions already performed are not undone.'),
      findsOneWidget,
    );
    expect(find.text('2 attachments will be preserved.'), findsOneWidget);
  });
}
