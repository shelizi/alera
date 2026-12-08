import 'dart:async';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_file_export.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_export_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;

class _Client implements MobileRuntimeClient {
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Connection extends HostConnectionController {
  @override
  Future<MobileRuntimeClient> build(String hostId) async => _Client();
}

const _entry = MobileWorkspaceDirectoryEntry(
  name: 'report.pdf',
  relativePath: 'assets/report.pdf',
  isDirectory: false,
  sizeBytes: 5,
);
const _bytes = [37, 80, 68, 70, 10];

MobileWorkspaceFileRange _receipt(String path) => MobileWorkspaceFileRange(
  relativePath: path,
  offset: 0,
  nextOffset: 5,
  totalBytes: 5,
  mimeType: 'application/pdf',
  isText: false,
  bytes: _bytes,
);

Future<void> _mount(
  WidgetTester tester,
  Directory root,
  WorkspaceExportRead read,
  bool Function() current,
  WorkspaceFileHandoff handoff, {
  WorkspaceZipSelection? selection,
  WorkspaceExportList? list,
}) async {
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2((_) => _Connection()),
      ],
      child: MaterialApp(
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(1.25)),
          child: child!,
        ),
        home: selection == null
            ? WorkspaceFileExportScreen(
                hostId: 'host',
                entry: _entry,
                read: read,
                isCurrent: current,
                temporaryDirectory: () async => root,
                handoff: handoff,
              )
            : WorkspaceFileExportScreen.zip(
                hostId: 'host',
                selection: selection,
                list: list!,
                read: read,
                isCurrent: current,
                temporaryDirectory: () async => root,
                handoff: handoff,
              ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> _wait(WidgetTester tester, bool Function() ready) async {
  for (var i = 0; i < 100; i++) {
    await Future<void>.delayed(const Duration(milliseconds: 15));
    await tester.pump(const Duration(milliseconds: 20));
    if (ready()) return;
  }
  fail('Export state did not settle.');
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  if (finder.evaluate().isEmpty) {
    await tester.scrollUntilVisible(
      finder,
      150,
      scrollable: find.byType(Scrollable).first,
    );
  }
  await tester.ensureVisible(finder);
  await tester.tap(finder);
  await tester.pump();
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  testWidgets(
    'ZIP review is explicit, lists exact contents, and download needs separate consent at 320dp',
    (tester) async {
      final root = (await tester.runAsync(
        () => Directory.systemTemp.createTemp('alera-zip-ui-'),
      ))!;
      addTearDown(() => root.delete(recursive: true));
      final selection = WorkspaceZipSelection(
        directory: 'assets',
        roots: [_entry],
        showHidden: false,
      );
      var lists = 0;
      var reads = 0;
      var actions = 0;
      await _mount(
        tester,
        root,
        (path, offset, count) async {
          reads++;
          expect(path, _entry.relativePath);
          return _receipt(path);
        },
        () => true,
        (file, action, origin) async {
          actions++;
          expect(file.mimeType, 'application/zip');
          expect(await file.file.length(), greaterThan(_bytes.length));
          return WorkspaceFileHandoffResult.saved;
        },
        selection: selection,
        list: (path, offset, limit, hidden) async {
          lists++;
          expect(path, 'assets');
          expect(hidden, isFalse);
          return const MobileWorkspaceDirectoryPage(
            items: [_entry],
            nextOffset: 1,
            hasMore: false,
          );
        },
      );
      expect(lists, 0);
      expect(reads, 0);
      expect(find.text('Download ZIP'), findsNothing);
      await _tap(tester, find.text('Review ZIP contents'));
      await tester.pumpAndSettle();
      expect(lists, 1);
      expect(reads, 0);
      expect(find.text('1 files · 0 folders'), findsOneWidget);
      await _tap(tester, find.text('View archive contents'));
      await tester.pumpAndSettle();
      expect(find.text('report.pdf'), findsOneWidget);
      Navigator.of(tester.element(find.text('report.pdf'))).pop();
      await tester.pumpAndSettle();
      await tester.runAsync(() async {
        await _tap(tester, find.text('Download ZIP'));
        await _wait(
          tester,
          () => find.text('Save to device').evaluate().isNotEmpty,
        );
        expect(lists, 3);
        expect(reads, 1);
        expect(actions, 0);
        await _tap(tester, find.text('Save to device'));
        await _wait(
          tester,
          () => find
              .text('Saved to the selected location.')
              .evaluate()
              .isNotEmpty,
        );
        expect(actions, 1);
        await tester.pumpWidget(const SizedBox.shrink());
        await tester.pump();
      });
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    '320dp export requires explicit download then each explicit system action',
    (tester) async {
      final root = (await tester.runAsync(
        () => Directory.systemTemp.createTemp('alera-export-ui-'),
      ))!;
      addTearDown(() => root.delete(recursive: true));
      final reads = <(String, int, int)>[];
      final calls = <WorkspaceFileHandoffAction>[];
      File? handed;
      await _mount(
        tester,
        root,
        (path, offset, count) async {
          reads.add((path, offset, count));
          return _receipt(path);
        },
        () => true,
        (file, action, origin) async {
          expect(await file.file.readAsBytes(), _bytes);
          expect(file.mimeType, 'application/pdf');
          expect(origin, isNotNull);
          handed = file.file;
          calls.add(action);
          return switch (action) {
            WorkspaceFileHandoffAction.save => WorkspaceFileHandoffResult.saved,
            WorkspaceFileHandoffAction.share =>
              WorkspaceFileHandoffResult.shared,
            WorkspaceFileHandoffAction.open =>
              WorkspaceFileHandoffResult.presented,
          };
        },
      );
      expect(reads, isEmpty);
      expect(calls, isEmpty);
      expect(find.text('Save to device'), findsNothing);
      await tester.runAsync(() async {
        await _tap(
          tester,
          find.byKey(const ValueKey('workspace-export-download')),
        );
        await _wait(
          tester,
          () => find.text('Save to device').evaluate().isNotEmpty,
        );
        expect(reads, [(_entry.relativePath, 0, 5)]);
        expect(calls, isEmpty);
        for (final (label, notice) in [
          ('Save to device', 'Saved to the selected location.'),
          ('Share file', 'System share action completed.'),
          ('Open in another app', 'System file action opened.'),
        ]) {
          await _tap(tester, find.text(label));
          await _wait(tester, () => find.text(notice).evaluate().isNotEmpty);
        }
        expect(calls, WorkspaceFileHandoffAction.values);
        expect(reads.length, 1);
        await tester.pumpWidget(const SizedBox.shrink());
        await tester.pump();
        expect(await handed!.exists(), isTrue);
      });
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'cancel or Host retirement during an in-flight range never publishes a file',
    (tester) async {
      final root = (await tester.runAsync(
        () => Directory.systemTemp.createTemp('alera-export-cancel-'),
      ))!;
      addTearDown(() => root.delete(recursive: true));
      var current = true;
      var reads = 0;
      final pending = <Completer<MobileWorkspaceFileRange>>[];
      await _mount(
        tester,
        root,
        (path, _, _) {
          reads++;
          final request = Completer<MobileWorkspaceFileRange>();
          pending.add(request);
          return request.future;
        },
        () => current,
        (_, _, _) async => throw StateError('Unexpected system handoff'),
      );
      await tester.runAsync(() async {
        await _tap(
          tester,
          find.byKey(const ValueKey('workspace-export-download')),
        );
        await _wait(tester, () => pending.length == 1);
        await _tap(tester, find.text('Cancel download'));
        pending.first.complete(_receipt(_entry.relativePath));
        await _wait(
          tester,
          () => find
              .byKey(const ValueKey('workspace-export-download'))
              .evaluate()
              .isNotEmpty,
        );
        expect(find.text('Download cancelled.'), findsOneWidget);
        expect(find.text('Save to device'), findsNothing);
        final cache = Directory(p.join(root.path, workspaceExportCacheName));
        expect(await cache.list().toList(), isEmpty);
        await _tap(
          tester,
          find.byKey(const ValueKey('workspace-export-download')),
        );
        await _wait(tester, () => pending.length == 2);
        current = false;
        await tester.pump(const Duration(milliseconds: 500));
        expect(
          find.text('Connection or folder changed. Reopen the file to export.'),
          findsOneWidget,
        );
        pending.last.complete(_receipt(_entry.relativePath));
        for (var i = 0; i < 40; i++) {
          await Future<void>.delayed(const Duration(milliseconds: 15));
          await tester.pump();
          if ((await cache.list().toList()).isEmpty) break;
        }
        expect(await cache.list().toList(), isEmpty);
        expect(find.text('Save to device'), findsNothing);
        expect(reads, 2);
        await tester.pumpWidget(const SizedBox.shrink());
      });
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('retired ready export is removed and cannot be handed off', (
    tester,
  ) async {
    final root = (await tester.runAsync(
      () => Directory.systemTemp.createTemp('alera-export-retire-'),
    ))!;
    addTearDown(() => root.delete(recursive: true));
    var current = true;
    await _mount(
      tester,
      root,
      (path, _, _) async => _receipt(path),
      () => current,
      (_, _, _) async => throw StateError('Unexpected handoff'),
    );
    await tester.runAsync(() async {
      await _tap(
        tester,
        find.byKey(const ValueKey('workspace-export-download')),
      );
      await _wait(
        tester,
        () => find.text('Save to device').evaluate().isNotEmpty,
      );
      final cache = Directory(p.join(root.path, workspaceExportCacheName));
      expect((await cache.list().toList()).length, 1);
      current = false;
      await tester.pump(const Duration(milliseconds: 500));
      expect(find.text('Save to device'), findsNothing);
      for (var i = 0; i < 40; i++) {
        await Future<void>.delayed(const Duration(milliseconds: 15));
        await tester.pump();
        if ((await cache.list().toList()).isEmpty) break;
      }
      expect(await cache.list().toList(), isEmpty);
      await tester.pumpWidget(const SizedBox.shrink());
    });
    expect(tester.takeException(), isNull);
  });

  test(
    'native handoff receives only the complete local path and MIME',
    () async {
      final root = await Directory.systemTemp.createTemp(
        'alera-export-channel-',
      );
      final file = await downloadWorkspaceFileExport(
        entry: _entry,
        temporaryRoot: root,
        isCurrent: () => true,
        read: (path, _, _) async => _receipt(path),
      );
      const channel = MethodChannel('dev.leynier.alera/workspace_file_handoff');
      final calls = <MethodCall>[];
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call);
        return call.method == 'save' ? 'saved' : 'presented';
      });
      addTearDown(() async {
        messenger.setMockMethodCallHandler(channel, null);
        await file.dispose();
        await root.delete(recursive: true);
      });
      expect(
        await handoffWorkspaceFile(file, WorkspaceFileHandoffAction.save, null),
        WorkspaceFileHandoffResult.saved,
      );
      expect(
        await handoffWorkspaceFile(file, WorkspaceFileHandoffAction.open, null),
        WorkspaceFileHandoffResult.presented,
      );
      expect(calls.map((c) => c.method), ['save', 'open']);
      for (final call in calls) {
        expect(call.arguments, {
          'path': file.file.path,
          'mime': 'application/pdf',
        });
      }
    },
  );
}
