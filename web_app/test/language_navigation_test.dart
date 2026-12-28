import 'dart:convert';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/language_navigation.dart';
import 'package:alera_web/src/features/workbench/presentation/document_editor.dart';
import 'package:crypto/crypto.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

const DocumentKey _key = (
  runtimeId: 'host',
  workspaceId: 'workspace',
  path: 'main.dart',
);

class _Client extends Fake implements MobileRuntimeClient {
  final queries = <MobileLanguageNavigationQuery>[];

  @override
  Future<MobileLanguageNavigationResult> navigateWorkspaceLanguage(
    MobileLanguageNavigationQuery query,
  ) async {
    query.validate();
    queries.add(query);
    throw StateError('No server.');
  }
}

void main() {
  test(
    'the unsaved text is asked about, against the file it is based on',
    () async {
      final client = _Client();
      final saved = '${sha256.convert(utf8.encode('old'))}';
      await expectLater(
        navigateFrom(
          client,
          _key,
          DocumentDraft.empty(saved).withText('void main() {}'),
          caret: 5,
          kind: .references,
        ),
        throwsStateError,
      );
      final query = client.queries.single;
      expect((query.expectedSha256, query.text), (saved, 'void main() {}'));
      expect((query.caretUtf16, query.kind.name), (5, 'references'));
    },
  );

  testWidgets('F12 looks up the symbol at the cursor', (tester) async {
    final asked = <(MobileLanguageNavigationKind, int?)>[];
    final controller = DocumentEditorController();
    addTearDown(controller.dispose);
    await tester.pumpWidget(
      ProviderScope(
        child: MaterialApp(
          home: Scaffold(
            body: DocumentEditor(
              document: _key,
              draft: DocumentDraft.empty('0').withText('one\ntwo'),
              controller: controller,
              line: 2,
              onNavigate: (kind) => asked.add((kind, controller.caret)),
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    await tester.sendKeyEvent(.f12);
    await tester.sendKeyDownEvent(.shiftLeft);
    await tester.sendKeyEvent(.f12);
    await tester.sendKeyUpEvent(.shiftLeft);
    await tester.sendKeyDownEvent(.controlLeft);
    await tester.sendKeyEvent(.f12);
    await tester.sendKeyUpEvent(.controlLeft);
    expect(asked, [
      (MobileLanguageNavigationKind.definition, 4),
      (MobileLanguageNavigationKind.references, 4),
      (MobileLanguageNavigationKind.implementation, 4),
    ]);
    await tester.pumpWidget(const SizedBox());
  });
}
