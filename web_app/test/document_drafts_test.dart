import 'dart:convert';

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/account/application/web_account_session.dart';
import 'package:alera_web/src/features/workbench/application/document_drafts.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:crypto/crypto.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

String _sha(String text) => sha256.convert(utf8.encode(text)).toString();

/// A Host with one file, which refuses to save over another version.
class _FakeClient extends Fake implements MobileRuntimeClient {
  _FakeClient(this.file);

  String file;
  void Function()? duringSave;
  Object? failure;

  @override
  Future<MobileWorkspaceTextSaveResult> saveWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String expectedSha256,
    required String text,
  }) async {
    if (failure case final failure?) throw failure;
    if (expectedSha256 != _sha(file)) throw StateError('File changed.');
    duringSave?.call();
    file = text;
    return .new(relativePath: relativePath, sha256: _sha(text), sizeBytes: 0);
  }

  @override
  Future<MobileWorkspaceFileRange> readWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    String? cwd,
    int offset = 0,
    int length = 0,
  }) async {
    final bytes = utf8.encode(file);
    return .new(
      relativePath: relativePath,
      offset: 0,
      nextOffset: bytes.length,
      totalBytes: bytes.length,
      mimeType: 'text/plain',
      isText: true,
      bytes: bytes,
    );
  }
}

class _Connection extends HostConnection {
  _Connection(this.client);
  final MobileRuntimeClient client;

  @override
  Future<MobileRuntimeClient> build(String runtimeId) async => client;
}

class _SignedOut extends WebAccountController {
  @override
  WebAccountSession? build() => null;
}

void main() {
  const key = (runtimeId: 'host', workspaceId: 'workspace', path: 'a.txt');

  (_FakeClient, DocumentDrafts, DocumentDraft Function()) edit(String file) {
    final client = _FakeClient(file);
    final container = ProviderContainer(
      overrides: [
        webAccountControllerProvider.overrideWith(_SignedOut.new),
        hostConnectionProvider.overrideWith2((_) => _Connection(client)),
      ],
    );
    addTearDown(container.dispose);
    final drafts = container.read(documentDraftsProvider.notifier)
      ..put(
        key,
        .of(
          MobileWorkspaceTextPreview(
            relativePath: 'a.txt',
            text: file,
            isText: true,
            totalBytes: utf8.encode(file).length,
            truncated: false,
            mimeType: 'text/plain',
            originalSha256: _sha(file),
          ),
        )!,
      );
    return (client, drafts, () => container.read(documentDraftsProvider)[key]!);
  }

  test('saving keeps the line breaks of the file', () async {
    final (client, drafts, draft) = edit('a\r\nb');
    expect(drafts.hasUnsaved, isFalse);
    drafts.edit(key, 'a\nb\nc');
    expect(drafts.hasUnsaved, isTrue);
    expect(await drafts.save(key), SaveOutcome.saved);
    expect(client.file, 'a\r\nb\r\nc');
    expect(draft().modified, isFalse);
    // The next save starts from the version just written.
    drafts.edit(key, 'z');
    expect(await drafts.save(key), SaveOutcome.saved);
    expect(client.file, 'z');
  });

  test('typing while saving is not lost', () async {
    final (client, drafts, draft) = edit('a');
    drafts.edit(key, 'b');
    client.duringSave = () => drafts.edit(key, 'bc');
    await drafts.save(key);
    expect(client.file, 'b');
    expect((draft().text, draft().modified), ('bc', true));
  });

  test('a newer version on the Host is replaced only on request', () async {
    final (client, drafts, draft) = edit('a');
    drafts.edit(key, 'mine');
    client.file = 'theirs';
    expect(await drafts.save(key), SaveOutcome.changedOnHost);
    expect((client.file, draft().text), ('theirs', 'mine'));
    expect(await drafts.save(key, overwrite: true), SaveOutcome.saved);
    expect(client.file, 'mine');
  });

  test('another failure is reported and keeps the edits', () async {
    final (client, drafts, draft) = edit('a');
    drafts.edit(key, 'mine');
    client.failure = StateError('Disk is full.');
    await expectLater(drafts.save(key), throwsStateError);
    expect(draft().modified, isTrue);
  });

  test('edits follow a renamed folder and go with a deleted one', () {
    final (_, drafts, draft) = edit('a');
    drafts.edit(key, 'mine');
    const old = (runtimeId: 'host', workspaceId: 'workspace', path: 'lib/x');
    const moved = (runtimeId: 'host', workspaceId: 'workspace', path: 'src/x');
    const other = (runtimeId: 'host', workspaceId: 'other', path: 'lib/x');
    const folder = (runtimeId: 'host', workspaceId: 'workspace', path: 'lib');
    const target = (runtimeId: 'host', workspaceId: 'workspace', path: 'src');
    const similar = (
      runtimeId: 'host',
      workspaceId: 'workspace',
      path: 'library',
    );
    for (final place in [old, other, similar]) {
      drafts.put(place, draft());
    }
    drafts.follow(folder, 'src');
    expect(drafts.state.keys, {key, moved, other, similar});
    expect(drafts.state[moved]!.text, 'mine');
    drafts.follow(target, null);
    expect(drafts.state.keys, {key, other, similar});
  });
}
