import 'dart:async';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_zip_create_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'mobile_workspace_zip_create_client_test.dart' as sample;

class _Client implements MobileRuntimeClient {
  final reviews = <(String, String)>[];
  final creates = <String>[];
  bool conflict = true;
  bool wrong = false;
  Completer<void>? reviewGate;
  @override
  bool get supportsWorkspaceZipCreate => true;

  @override
  Future<WorkspaceZipCreateReview> reviewWorkspaceZipCreate({
    required String workspaceId,
    required WorkspaceZipCreateSelection selection,
    required String directory,
    required String name,
  }) async {
    reviews.add((directory, name));
    if (reviewGate != null) await reviewGate!.future;
    if (conflict && name == 'workspace-selection.zip') {
      throw const MobileRuntimeConflictException(
        code: 'mobile_workspace_zip_exists',
        message: 'exists',
      );
    }
    return WorkspaceZipCreateReview.parse(
      sample.reviewJson(selection, directory, name),
      workspaceId,
      selection,
      directory,
      name,
    );
  }

  @override
  Future<WorkspaceZipCreateReceipt> createWorkspaceZip({
    required WorkspaceZipCreateReview review,
  }) async {
    creates.add(review.destination);
    return WorkspaceZipCreateReceipt(
      destination: wrong ? 'elsewhere.zip' : review.destination,
      sizeBytes: 246,
      sha256: sample.digest,
    );
  }

  @override
  Future<MobileWorkspaceDirectoryPage> listWorkspaceDirectory({
    required String workspaceId,
    String relativePath = '',
    int offset = 0,
    int limit = 100,
    bool showHidden = false,
    MobileWorkspaceDirectoryView? view,
  }) async {
    expect(workspaceId, 'ws');
    return MobileWorkspaceDirectoryPage(
      items: relativePath.isEmpty
          ? const [
              MobileWorkspaceDirectoryEntry(
                name: 'source',
                relativePath: 'source',
                isDirectory: true,
                sizeBytes: 0,
              ),
              MobileWorkspaceDirectoryEntry(
                name: 'target',
                relativePath: 'target',
                isDirectory: true,
                sizeBytes: 0,
              ),
            ]
          : [],
      nextOffset: relativePath.isEmpty ? 2 : 0,
      hasMore: false,
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Connection extends HostConnectionController {
  _Connection(this.client);
  final MobileRuntimeClient client;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => client;
}

Future<void> _mount(
  WidgetTester tester,
  _Client client,
  bool Function() current,
  VoidCallback mutation, {
  ValueNotifier<Locale>? language,
}) async {
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  final locale = language ?? ValueNotifier<Locale>(const Locale('en'));
  if (language == null) addTearDown(locale.dispose);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(client),
        ),
      ],
      child: ValueListenableBuilder<Locale>(
        valueListenable: locale,
        builder: (_, value, _) => MaterialApp(
          locale: value,
          supportedLocales: const [Locale('en'), Locale('ja')],
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(context)
                .copyWith(textScaler: TextScaler.linear(1.25)),
            child: child!,
          ),
          home: WorkspaceZipCreateScreen(
            hostId: 'host',
            workspaceId: 'ws',
            selection: sample.selection(),
            client: client,
            isCurrent: current,
            onMutationAttempted: mutation,
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> _show(WidgetTester tester, Finder finder) async {
  if (finder.evaluate().isEmpty) {
    await tester.scrollUntilVisible(
      finder,
      160,
      scrollable: find.byType(Scrollable).last,
    );
  }
  await tester.ensureVisible(finder);
  await tester.pumpAndSettle();
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  await _show(tester, finder);
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

Future<void> _name(WidgetTester tester, String value) async {
  final field = find.byKey(const ValueKey('workspace-zip-create-name'));
  await _show(tester, field);
  await tester.enterText(field, value);
  await tester.testTextInput.receiveAction(TextInputAction.done);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('language switch preserves reviewed ZIP and exact name', (
    tester,
  ) async {
    final client = _Client()..conflict = false;
    final language = ValueNotifier<Locale>(const Locale('en'));
    addTearDown(language.dispose);
    var mutations = 0;
    await _mount(
      tester,
      client,
      () => true,
      () => mutations++,
      language: language,
    );
    await _name(tester, 'archive-{count}.zip');
    await _tap(tester, find.text('Review ZIP'));
    expect(client.reviews, [('source', 'archive-{count}.zip')]);
    language.value = const Locale('ja');
    await tester.pumpAndSettle();
    expect(find.text('ZIP を作成'), findsOneWidget);
    expect(client.reviews.length, 1);
    expect(client.creates, isEmpty);
    await _tap(tester, find.text('ZIP を作成'));
    expect(client.creates, ['source/archive-{count}.zip']);
    expect(mutations, 1);
  });

  testWidgets(
    '320dp ZIP creation reviews conflicts, destination folder and inventory before confirmation',
    (tester) async {
      final client = _Client();
      var mutations = 0;
      await _mount(tester, client, () => true, () => mutations++);
      expect(client.reviews, isEmpty);
      expect(client.creates, isEmpty);
      await _tap(tester, find.text('Review ZIP'));
      expect(client.reviews, [('source', 'workspace-selection.zip')]);
      expect(client.creates, isEmpty);
      await _show(tester, find.textContaining('Destination already exists'));
      expect(find.textContaining('Destination already exists'), findsOneWidget);
      await _name(tester, 'new.zip');
      await _tap(tester, find.text('/source'));
      expect(find.text('Choose destination folder'), findsOneWidget);
      await _tap(tester, find.text('target'));
      await _tap(tester, find.text('Select this folder'));
      await _tap(tester, find.text('Review ZIP'));
      expect(client.reviews.last, ('target', 'new.zip'));
      expect(client.creates, isEmpty);
      await _tap(tester, find.text('View ZIP contents'));
      expect(find.text('assets/資料.bin'), findsOneWidget);
      expect(find.text('assets/empty'), findsOneWidget);
      Navigator.of(tester.element(find.text('assets/empty'))).pop();
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Create ZIP'));
      expect(client.creates, ['target/new.zip']);
      expect(mutations, 1);
      expect(find.text('Done'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'filename edits invalidate review and unconfirmed receipt prevents retry',
    (tester) async {
      final client = _Client()
        ..conflict = false
        ..wrong = true;
      var mutations = 0;
      await _mount(tester, client, () => true, () => mutations++);
      await _tap(tester, find.text('Review ZIP'));
      expect(find.text('Create ZIP'), findsOneWidget);
      await _name(tester, 'changed.zip');
      expect(find.text('Create ZIP'), findsNothing);
      await _tap(tester, find.text('Review ZIP'));
      await _tap(tester, find.text('Create ZIP'));
      expect(client.creates, ['source/changed.zip']);
      expect(mutations, 1);
      await _show(tester, find.textContaining('ZIP result is unconfirmed'));
      expect(find.textContaining('ZIP result is unconfirmed'), findsOneWidget);
      expect(find.text('Create ZIP'), findsNothing);
      expect(find.text('Review ZIP'), findsNothing);
      expect(find.text('Done'), findsOneWidget);
    },
  );

  testWidgets('Host replacement during review never enables archive creation', (
    tester,
  ) async {
    final client = _Client()
      ..conflict = false
      ..reviewGate = Completer<void>();
    var current = true;
    await _mount(tester, client, () => current, () {
      fail('unexpected mutation');
    });
    await tester.tap(find.text('Review ZIP'));
    await tester.pump();
    expect(client.reviews.length, 1);
    current = false;
    await tester.pump(const Duration(milliseconds: 500));
    client.reviewGate!.complete();
    await tester.pumpAndSettle();
    await _show(tester, find.textContaining('Host or selection changed'));
    expect(find.textContaining('Host or selection changed'), findsOneWidget);
    expect(find.text('Create ZIP'), findsNothing);
    expect(client.creates, isEmpty);
  });
}
