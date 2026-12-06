import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/domain/mobile_git_archive.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_archive_download.dart';
import 'package:crypto/crypto.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_archive_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

MobileGitArchiveReceipt _receipt(List<int> bytes, {String? digest}) =>
    MobileGitArchiveReceipt.fromJson({
      'workspaceId': 'ws',
      'archiveId': 'a' * 32,
      'targetOid': 'b' * 40,
      'format': 'zip',
      'fileName': 'git-${'b' * 12}.zip',
      'totalBytes': bytes.length,
      'sha256': digest ?? sha256.convert(bytes).toString(),
    });

class _ArchiveClient implements MobileRuntimeClient {
  final pending = Completer<MobileGitArchiveReceipt>();
  final started = <(String, String, MobileGitArchiveFormat)>[];
  final released = <String>[];
  int reads = 0;

  @override
  bool get supportsWorkspaceGitArchive => true;

  @override
  Future<MobileGitArchiveReceipt> startWorkspaceGitArchive({
    required String workspaceId,
    required String targetOid,
    required MobileGitArchiveFormat format,
    MobileGitSelectedTag? tag,
  }) {
    started.add((workspaceId, targetOid, format));
    return pending.future;
  }

  @override
  Future<Uint8List> readWorkspaceGitArchive(
    MobileGitArchiveReceipt receipt,
    int offset,
  ) async {
    reads++;
    return Uint8List(0);
  }

  @override
  Future<void> releaseWorkspaceGitArchive(
    MobileGitArchiveReceipt receipt,
  ) async {
    released.add(receipt.archiveId);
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

void main() {
  testWidgets(
    '320dp archive screen reviews TAR choice and cancels preparation without download',
    (tester) async {
      tester.view.physicalSize = const Size(320, 740);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final client = _ArchiveClient();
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
            home: WorkspaceGitArchiveScreen(
              hostId: 'host',
              workspaceId: 'ws',
              targetOid: 'b' * 40,
              targetLabel: 'Release',
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('TAR'));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('Download archive'));
      await tester.tap(find.text('Download archive'));
      await tester.pumpAndSettle();
      expect(find.textContaining('Download a TAR'), findsOneWidget);
      expect(client.started, isEmpty);
      await tester.tap(find.widgetWithText(FilledButton, 'Export'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 350));
      expect(client.started.single, (
        'ws',
        'b' * 40,
        MobileGitArchiveFormat.tar,
      ));
      await tester.ensureVisible(find.text('Cancel export'));
      await tester.tap(find.text('Cancel export'));
      await tester.pump();
      final receipt = MobileGitArchiveReceipt.fromJson({
        'workspaceId': 'ws',
        'archiveId': 'a' * 32,
        'targetOid': 'b' * 40,
        'format': 'tar',
        'fileName': 'git-${'b' * 12}.tar',
        'totalBytes': 5,
        'sha256': 'c' * 64,
      });
      client.pending.complete(receipt);
      await tester.pumpAndSettle();
      expect(client.reads, 0);
      expect(client.released, [receipt.archiveId]);
      expect(find.text('Export cancelled.'), findsOneWidget);
      expect(find.text('Save or share archive'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  test('archive receipt rejects traversal, oversize and mismatched range', () {
    final data = [1, 2, 3, 4, 5];
    final receipt = _receipt(data);
    final payload = <String, Object?>{
      'archiveId': receipt.archiveId,
      'offset': 0,
      'nextOffset': 5,
      'totalBytes': 5,
      'dataBase64': base64Encode(data),
    };
    expect(decodeMobileGitArchiveChunk(receipt, 0, 5, payload), data);
    expect(
      () => decodeMobileGitArchiveChunk(receipt, 0, 5, {
        ...payload,
        'nextOffset': 4,
      }),
      throwsFormatException,
    );
    expect(
      () => decodeMobileGitArchiveChunk(receipt, 0, 5, {
        ...payload,
        'archiveId': 'c' * 32,
      }),
      throwsFormatException,
    );
    expect(
      () => MobileGitArchiveReceipt.fromJson({
        'workspaceId': 'ws',
        'archiveId': 'a' * 32,
        'targetOid': 'b' * 40,
        'format': 'zip',
        'fileName': '../escape.zip',
        'totalBytes': 5,
        'sha256': 'c' * 64,
      }),
      throwsFormatException,
    );
  });

  test('archive streaming verifies checksum and removes corrupted or cancelled files', () async {
    final dir = await Directory.systemTemp.createTemp(
      'alera-mobile-archive-test',
    );
    addTearDown(() => dir.delete(recursive: true));
    final data = Uint8List.fromList(
      List.generate(maxMobileGitArchiveChunkBytes + 13, (i) => i % 251),
    );
    final receipt = _receipt(data);
    final output = File('${dir.path}/archive.zip');
    final offsets = <int>[];
    final progress = <int>[];
    Future<Uint8List> read(int offset) async {
      offsets.add(offset);
      final end = (offset + maxMobileGitArchiveChunkBytes).clamp(
        0,
        data.length,
      );
      return Uint8List.sublistView(data, offset, end);
    }

    await downloadMobileGitArchive(
      receipt: receipt,
      output: output,
      read: read,
      cancelled: () => false,
      onProgress: progress.add,
    );
    expect(offsets, [0, maxMobileGitArchiveChunkBytes]);
    expect(progress, [maxMobileGitArchiveChunkBytes, data.length]);
    expect(await output.readAsBytes(), data);
    await expectLater(
      downloadMobileGitArchive(
        receipt: _receipt(data, digest: '0' * 64),
        output: output,
        read: read,
        cancelled: () => false,
        onProgress: (_) {},
      ),
      throwsFormatException,
    );
    expect(await output.exists(), isFalse);
    var cancelled = false;
    await expectLater(
      downloadMobileGitArchive(
        receipt: receipt,
        output: output,
        read: read,
        cancelled: () => cancelled,
        onProgress: (_) {
          cancelled = true;
        },
      ),
      throwsA(isA<MobileGitArchiveCancelled>()),
    );
    expect(await output.exists(), isFalse);
  });
}
