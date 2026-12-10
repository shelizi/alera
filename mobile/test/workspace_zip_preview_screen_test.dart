import 'dart:async';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_zip_preview_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'mobile_workspace_zip_client_test.dart' as sample;

class _Client implements MobileRuntimeClient {
  int inspections = 0;
  final reviews = <(String, String)>[];
  final extracts = <String>[];
  bool conflict = true;
  bool wrong = false;
  Completer<void>? inspectGate;
  @override
  bool get supportsWorkspaceZip => true;

  @override
  Future<WorkspaceZipInventory> inspectWorkspaceZip({
    required String workspaceId,
    required MobileWorkspaceDirectoryEntry entry,
  }) async {
    inspections++;
    expect(workspaceId, 'ws');
    expect(entry.relativePath, sample.source.relativePath);
    if (inspectGate != null) await inspectGate!.future;
    return WorkspaceZipInventory.parse(sample.inventoryJson(), entry);
  }

  @override
  Future<WorkspaceZipDestinationReview> reviewWorkspaceZipDestination({
    required String workspaceId,
    required WorkspaceZipInventory inventory,
    required String directory,
    required String name,
  }) async {
    reviews.add((directory, name));
    if (conflict && name == 'sample') {
      throw const MobileRuntimeConflictException(
        code: 'mobile_workspace_zip_exists',
        message: 'exists',
      );
    }
    return WorkspaceZipDestinationReview.parse(
      sample.reviewJson(directory, name),
      workspaceId,
      inventory,
      directory,
      name,
    );
  }

  @override
  Future<String> extractWorkspaceZip({
    required WorkspaceZipDestinationReview review,
  }) async {
    extracts.add(review.destination);
    return wrong ? 'wrong' : review.destination;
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
          ? [
              const MobileWorkspaceDirectoryEntry(
                name: 'target',
                relativePath: 'target',
                isDirectory: true,
                sizeBytes: 0,
              ),
              const MobileWorkspaceDirectoryEntry(
                name: 'assets',
                relativePath: 'assets',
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
  VoidCallback mutation,
) async {
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(client),
        ),
      ],
      child: MaterialApp(
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(1.25)),
          child: child!,
        ),
        home: WorkspaceZipPreviewScreen(
          hostId: 'host',
          workspaceId: 'ws',
          entry: sample.source,
          client: client,
          isCurrent: current,
          onMutationAttempted: mutation,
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

void main() {
  testWidgets(
    '320dp ZIP preview, existing-name conflict, verified directory picker, separate extraction consent',
    (tester) async {
      final client = _Client();
      var mutations = 0;
      await _mount(tester, client, () => true, () => mutations++);
      expect(client.inspections, 0);
      expect(client.reviews, isEmpty);
      expect(client.extracts, isEmpty);
      await _tap(tester, find.text('Inspect ZIP'));
      expect(client.inspections, 1);
      expect(find.text('1 files · 2 folders'), findsOneWidget);
      await _tap(tester, find.text('View ZIP contents'));
      expect(find.text('資料/data.bin'), findsOneWidget);
      expect(find.text('empty'), findsOneWidget);
      Navigator.of(tester.element(find.text('資料/data.bin'))).pop();
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Review destination'));
      expect(client.reviews, [('assets', 'sample')]);
      expect(find.textContaining('Destination already exists'), findsOneWidget);
      expect(client.extracts, isEmpty);
      await _show(
        tester,
        find.byKey(const ValueKey('workspace-zip-destination-name')),
      );
      await tester.enterText(
        find.byKey(const ValueKey('workspace-zip-destination-name')),
        'new',
      );
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      await _tap(tester, find.text('/assets'));
      expect(find.text('Choose destination folder'), findsOneWidget);
      expect(find.byTooltip('New folder'), findsNothing);
      await _tap(tester, find.text('target'));
      await _tap(tester, find.text('Select this folder'));
      expect(find.text('/target'), findsOneWidget);
      await _tap(tester, find.text('Review destination'));
      expect(client.reviews.last, ('target', 'new'));
      expect(client.extracts, isEmpty);
      await _tap(tester, find.text('Extract ZIP'));
      expect(client.extracts, ['target/new']);
      expect(mutations, 1);
      expect(find.text('Done'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'name edits invalidate review; mismatched extraction result blocks retry',
    (tester) async {
      final client = _Client()
        ..conflict = false
        ..wrong = true;
      var mutations = 0;
      await _mount(tester, client, () => true, () => mutations++);
      await _tap(tester, find.text('Inspect ZIP'));
      await _tap(tester, find.text('Review destination'));
      expect(find.text('Extract ZIP'), findsOneWidget);
      await _show(
        tester,
        find.byKey(const ValueKey('workspace-zip-destination-name')),
      );
      await tester.enterText(
        find.byKey(const ValueKey('workspace-zip-destination-name')),
        'changed',
      );
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(find.text('Extract ZIP'), findsNothing);
      await _tap(tester, find.text('Review destination'));
      await _tap(tester, find.text('Extract ZIP'));
      expect(client.extracts, ['assets/changed']);
      expect(mutations, 1);
      expect(
        find.textContaining('Extraction result is not confirmed'),
        findsOneWidget,
      );
      expect(find.text('Extract ZIP'), findsNothing);
      expect(find.text('Review destination'), findsNothing);
    },
  );

  testWidgets('scope replacement during inventory read never enables a write', (
    tester,
  ) async {
    final client = _Client()..inspectGate = Completer<void>();
    var current = true;
    await _mount(tester, client, () => current, () {
      fail('unexpected mutation');
    });
    await tester.tap(find.text('Inspect ZIP'));
    await tester.pump();
    expect(client.inspections, 1);
    current = false;
    await tester.pump(const Duration(milliseconds: 500));
    client.inspectGate!.complete();
    await tester.pumpAndSettle();
    expect(find.textContaining('Host or folder changed'), findsOneWidget);
    expect(find.text('Review destination'), findsNothing);
    expect(client.extracts, isEmpty);
  });
}
