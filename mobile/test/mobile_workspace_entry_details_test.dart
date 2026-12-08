import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_details_sheet.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

const folder = MobileWorkspaceDirectoryEntry(
  name: '資料',
  relativePath: 'src/資料',
  isDirectory: true,
  sizeBytes: 0,
);
const file = MobileWorkspaceDirectoryEntry(
  name: 'note.txt',
  relativePath: 'src/note.txt',
  isDirectory: false,
  sizeBytes: 10,
);

Map<String, Object?> detailJson(
  MobileWorkspaceDirectoryEntry entry, {
  bool calculate = false,
  bool hidden = false,
  bool partial = false,
  String style = 'windows',
}) => {
  'relativePath': entry.relativePath,
  'isDirectory': entry.isDirectory,
  'includeHidden': hidden,
  'absolutePath': style == 'windows'
      ? r'D:\Workspace\repo\' + entry.relativePath.replaceAll('/', r'\')
      : '/srv/repo/${entry.relativePath}',
  'pathStyle': style,
  'fileSizeBytes': entry.isDirectory ? null : 42,
  'modifiedAtMs': 1700000000000,
  'contents': calculate
      ? {
          'files': partial ? 9998 : 2,
          'folders': 1,
          'totalBytes': 4096,
          'excludedEntries': 1,
          'scannedEntries': partial ? 10000 : 4,
          'limit': partial ? 'entryLimit' : null,
        }
      : null,
};

WorkspaceEntryDetails parse(
  MobileWorkspaceDirectoryEntry entry,
  Map<String, Object?> data, {
  bool calculate = false,
  bool hidden = false,
}) => WorkspaceEntryDetails.parse(
  data,
  entry,
  includeHidden: hidden,
  calculateContents: calculate,
);

class _Host {
  late HttpServer server;
  final sockets = <WebSocket>[];
  MobileRuntimeClient? client;
  final calls = <(String, Map<String, Object?>)>[];
  bool supported = true;
  String? wrong;
  bool closing = false;
  Future<void> open() async {
    server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    server.listen((request) async {
      final socket = await WebSocketTransformer.upgrade(request);
      sockets.add(socket);
      socket.listen((raw) {
        if (closing) return;
        final message = jsonDecode(raw as String) as Map<String, Object?>;
        final type = message['type'] as String;
        final payload = (message['payload'] as Map? ?? {})
            .cast<String, Object?>();
        calls.add((type, payload));
        Map<String, Object?> response = {};
        switch (type) {
          case 'mobile.hello':
            response = {
              'runtimeCapabilities': [
                if (supported) mobileWorkspaceEntryDetailsCapability,
              ],
            };
          case 'mobile.workspaceEntry.details':
            final entry = payload['isDirectory'] == true ? folder : file;
            final details = detailJson(
              entry,
              calculate: payload['calculateContents'] == true,
              hidden: payload['includeHidden'] == true,
            );
            if (wrong == 'path') {
              details['relativePath'] = 'other';
            }
            response = {
              'workspaceId': wrong == 'scope' ? 'other' : 'ws',
              'details': details,
            };
        }
        if (message['id'] != null && socket.readyState == WebSocket.open) {
          socket.add(
            jsonEncode({'id': message['id'], 'ok': true, 'payload': response}),
          );
        }
      });
    });
  }

  Future<MobileRuntimeClient> connect() async {
    final value = await MobileRuntimeClient.connect(
      'ws://${server.address.address}:${server.port}',
    );
    await value.authenticate(deviceId: 'phone', deviceToken: 'token');
    client = value;
    return value;
  }

  Future<void> close() async {
    closing = true;
    await client?.dispose();
    for (final socket in sockets) {
      await socket.close();
    }
    await server.close(force: true);
  }
}

Future<void> mountDetails(
  WidgetTester tester, {
  required Future<WorkspaceEntryDetails> Function(bool) load,
  required bool Function() current,
  MobileWorkspaceDirectoryEntry entry = folder,
  bool hidden = false,
}) async {
  tester.view.physicalSize = const Size(320, 640);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    MaterialApp(
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(context)
            .copyWith(textScaler: TextScaler.linear(1.25)),
        child: child!,
      ),
      home: Scaffold(
        body: WorkspaceFileDetailsSheet(
          entry: entry,
          isCurrent: current,
          read: (_, _, _) async => throw StateError('Must not read file bytes'),
          loadHostDetails: load,
          includeHidden: hidden,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> show(WidgetTester tester, Finder finder) async {
  if (finder.evaluate().isEmpty) {
    await tester.scrollUntilVisible(
      finder,
      100,
      scrollable: find.byType(Scrollable).first,
    );
  }
  await tester.ensureVisible(finder);
  await tester.pumpAndSettle();
}

void main() {
  test('Host paths retain native Windows drive, UNC and POSIX formats', () {
    expect(
      parse(folder, detailJson(folder)).absolutePath,
      r'D:\Workspace\repo\src\資料',
    );
    expect(
      parse(folder, detailJson(folder, style: 'posix')).absolutePath,
      '/srv/repo/src/資料',
    );
    expect(
      parse(
        folder,
        detailJson(folder)..['absolutePath'] = r'\\server\share\repo\src\資料',
      ).pathStyle,
      'windows',
    );
    expect(parse(file, detailJson(file)).fileSizeBytes, 42);
    for (final path in [
      r'D:relative\src\資料',
      r'D:\repo\other',
      r'\\.\pipe\src\資料',
      r'D:\repo\..\src\資料',
      '/srv/repo/src/資料',
      'D:\\repo\\src\\資料\n',
    ]) {
      expect(
        () => parse(folder, detailJson(folder)..['absolutePath'] = path),
        throwsFormatException,
        reason: path,
      );
    }
    expect(
      () => parse(
        folder,
        detailJson(folder, style: 'posix')..['absolutePath'] = '/srv/../src/資料',
      ),
      throwsFormatException,
    );
  });

  test('folder metadata and bounded partial results cannot be confused', () {
    expect(parse(folder, detailJson(folder)).contents, isNull);
    final complete = parse(
      folder,
      detailJson(folder, calculate: true),
      calculate: true,
    ).contents!;
    expect(complete.complete, isTrue);
    expect(complete.totalBytes, 4096);
    expect(complete.files, 2);
    expect(complete.folders, 1);
    final partial = parse(
      folder,
      detailJson(folder, calculate: true, partial: true),
      calculate: true,
    ).contents!;
    expect(partial.complete, isFalse);
    expect(partial.limit, 'entryLimit');
    for (final change in <Map<String, Object?>>[
      {'files': 10001},
      {'totalBytes': -1},
      {'folders': -1},
      {'scannedEntries': 3},
      {'limit': 'unknown'},
      {'limit': 'entryLimit'},
      {'files': 0, 'folders': 3},
    ]) {
      final data = detailJson(folder, calculate: true);
      (data['contents'] as Map).addAll(change);
      expect(
        () => parse(folder, data, calculate: true),
        throwsFormatException,
        reason: '$change',
      );
    }
    expect(
      () => parse(folder, detailJson(folder, calculate: true)),
      throwsFormatException,
    );
    expect(
      () => parse(folder, detailJson(folder), calculate: true),
      throwsFormatException,
    );
    expect(
      () => parse(folder, detailJson(folder, hidden: true)),
      throwsFormatException,
    );
    expect(
      () => parse(file, detailJson(file)..['isDirectory'] = true),
      throwsFormatException,
    );
  });

  test(
    'authenticated request returns scoped metadata and opt-in contents',
    () async {
      final host = _Host();
      await host.open();
      addTearDown(host.close);
      final client = await host.connect();
      expect(client.supportsWorkspaceEntryDetails, isTrue);
      final lazy = await client.inspectWorkspaceEntryDetails(
        workspaceId: 'ws',
        entry: folder,
        includeHidden: false,
      );
      expect(lazy.contents, isNull);
      expect(host.calls.last.$1, 'mobile.workspaceEntry.details');
      expect(host.calls.last.$2, {
        'workspaceId': 'ws',
        'relativePath': 'src/資料',
        'isDirectory': true,
        'includeHidden': false,
        'calculateContents': false,
      });
      final details = await client.inspectWorkspaceEntryDetails(
        workspaceId: 'ws',
        entry: folder,
        includeHidden: true,
        calculateContents: true,
      );
      expect(details.includeHidden, isTrue);
      expect(details.contents!.totalBytes, 4096);
      expect(host.calls.last.$2['calculateContents'], isTrue);
      for (final wrong in ['scope', 'path']) {
        host.wrong = wrong;
        await expectLater(
          client.inspectWorkspaceEntryDetails(
            workspaceId: 'ws',
            entry: folder,
            includeHidden: false,
          ),
          throwsFormatException,
        );
      }
      final legacy = _Host()..supported = false;
      await legacy.open();
      addTearDown(legacy.close);
      final old = await legacy.connect();
      expect(old.supportsWorkspaceEntryDetails, isFalse);
      await expectLater(
        old.inspectWorkspaceEntryDetails(
          workspaceId: 'ws',
          entry: file,
          includeHidden: false,
        ),
        throwsArgumentError,
      );
      expect(
        legacy.calls.where(
          (call) => call.$1 == 'mobile.workspaceEntry.details',
        ),
        isEmpty,
      );
    },
  );

  testWidgets(
    '320dp folder details scans only on tap and labels partial totals',
    (tester) async {
      var calls = 0;
      await mountDetails(
        tester,
        current: () => true,
        load: (calculate) async {
          expect(calculate, isTrue);
          calls++;
          return parse(
            folder,
            detailJson(folder, calculate: true, partial: calls == 1),
            calculate: true,
          );
        },
      );
      expect(calls, 0);
      expect(find.text('Folder size not calculated'), findsOneWidget);
      final button = find.byKey(const ValueKey('file-details-host-metadata'));
      await show(tester, button);
      await tester.tap(button);
      await tester.pumpAndSettle();
      expect(calls, 1);
      final partial = find.byKey(const ValueKey('folder-details-partial'));
      await show(tester, partial);
      expect(find.textContaining('10,000-entry scan limit'), findsOneWidget);
      expect(find.text('At least 4.0 KiB (4096 bytes)'), findsOneWidget);
      await show(tester, button);
      await tester.tap(button);
      await tester.pumpAndSettle();
      expect(calls, 2);
      expect(partial, findsNothing);
      expect(find.text('4.0 KiB (4096 bytes)'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'scope retirement discards late Host details and disables full-path copy',
    (tester) async {
      final pending = Completer<WorkspaceEntryDetails>();
      var current = true;
      await mountDetails(
        tester,
        current: () => current,
        entry: file,
        load: (calculate) {
          expect(calculate, isFalse);
          return pending.future;
        },
      );
      final button = find.byKey(const ValueKey('file-details-host-metadata'));
      await show(tester, button);
      await tester.tap(button);
      await tester.pump();
      current = false;
      await tester.pump(const Duration(milliseconds: 500));
      pending.complete(parse(file, detailJson(file)));
      await tester.pumpAndSettle();
      expect(find.textContaining('Host or folder changed'), findsOneWidget);
      expect(find.text(r'D:\Workspace\repo\src\note.txt'), findsNothing);
      final copy = find.byKey(const ValueKey('file-details-copy-full-path'));
      expect(tester.widget<OutlinedButton>(copy).onPressed, isNull);
      expect(tester.takeException(), isNull);
    },
  );
}
