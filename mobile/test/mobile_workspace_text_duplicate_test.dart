import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_duplicate.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:crypto/crypto.dart' as crypto;
import 'package:flutter_test/flutter_test.dart';

Future<MobileWorkspaceTextPreview> preview(
  String text, {
  String path = 'src/main.dart',
}) {
  final bytes = utf8.encode(text);
  return loadWorkspaceTextPreview((offset, length) async {
    final end = (offset + length).clamp(offset, bytes.length);
    return MobileWorkspaceFileRange(
      relativePath: path,
      offset: offset,
      nextOffset: end,
      totalBytes: bytes.length,
      mimeType: 'text/plain',
      isText: true,
      bytes: bytes.sublist(offset, end),
    );
  });
}

void main() {
  test(
    'reviewed move preserves basename and sends exact original digest',
    () async {
      final observed = await preview('\ufeff中文\r\n');
      final calls = <(String, String, String)>[];
      Future<String> move(String path, String folder, String sha) async {
        calls.add((path, folder, sha));
        return 'docs/main.dart';
      }

      expect(
        await moveReviewedWorkspaceText(
          observed: observed,
          destinationDirectory: 'docs',
          move: move,
          scopeCurrent: () => true,
        ),
        'docs/main.dart',
      );
      expect(calls, [
        (
          'src/main.dart',
          'docs',
          crypto.sha256.convert(utf8.encode('\ufeff中文\r\n')).toString(),
        ),
      ]);
      await expectLater(
        moveReviewedWorkspaceText(
          observed: observed,
          destinationDirectory: 'SRC',
          move: move,
          scopeCurrent: () => true,
        ),
        throwsArgumentError,
      );
      await expectLater(
        moveReviewedWorkspaceText(
          observed: observed,
          destinationDirectory: 'docs',
          move: move,
          scopeCurrent: () => false,
        ),
        throwsStateError,
      );
      expect(calls.length, 1);
      await expectLater(
        moveReviewedWorkspaceText(
          observed: observed,
          destinationDirectory: 'other',
          move: move,
          scopeCurrent: () => true,
        ),
        throwsStateError,
      );
      expect(calls.length, 2);
    },
  );

  test('exact payload keeps UTF-8 BOM, CRLF, empty and interior BOM', () async {
    for (final value in [
      '',
      '中文\r\n😀\n',
      '\ufeff中文\r\n',
      '\ufeff\ufefffirst',
      'a\ufeffb',
    ]) {
      expect(exactWorkspaceDuplicateText(await preview(value)), value);
    }
    expect(exactWorkspaceDuplicateText(await preview('a\u0000b')), isNull);
    expect(
      exactWorkspaceDuplicateText(await preview('x' * (256 * 1024 + 1))),
      isNull,
    );
    expect(
      exactWorkspaceDuplicateText(
        MobileWorkspaceTextPreview(
          relativePath: 'file',
          text: 'other',
          isText: true,
          totalBytes: 5,
          truncated: false,
          mimeType: 'text/plain',
          originalSha256: 'wrong',
        ),
      ),
      isNull,
    );
  });

  test('portable target never accepts a path, device name or case alias', () {
    expect(suggestWorkspaceDuplicateName('main.dart'), 'main copy.dart');
    expect(suggestWorkspaceDuplicateName('.env'), '.env copy');
    expect(
      workspaceDuplicatePath('src/main.dart', 'main copy.dart'),
      'src/main copy.dart',
    );
    for (final invalid in [
      '../x',
      'MAIN.DART',
      'CON.txt',
      'foo.',
      '.git',
      'x' * 256,
    ]) {
      expect(
        () => workspaceDuplicatePath('src/main.dart', invalid),
        throwsArgumentError,
      );
    }
  });

  test(
    'cross-folder target keeps the filename, but rejects unsafe folders',
    () {
      expect(workspaceCopyPath('src/main.dart', '', 'main.dart'), 'main.dart');
      expect(
        workspaceCopyPath('src/main.dart', 'docs/nested', 'main.dart'),
        'docs/nested/main.dart',
      );
      for (final folder in [
        '../outside',
        '/root',
        'foo//bar',
        '.git',
        'src/..',
        'SRC',
      ]) {
        expect(
          () => workspaceCopyPath('src/main.dart', folder, 'main.dart'),
          throwsArgumentError,
        );
      }
    },
  );

  test('source and authenticated scope are rechecked before create', () async {
    final observed = await preview('initial');
    var current = true;
    var calls = 0;
    Future<MobileWorkspaceTextSaveResult> create(
      String path,
      String text,
    ) async {
      calls++;
      return MobileWorkspaceTextSaveResult(
        relativePath: path,
        sha256: crypto.sha256.convert(utf8.encode(text)).toString(),
        sizeBytes: utf8.encode(text).length,
      );
    }

    await expectLater(
      duplicateReviewedWorkspaceText(
        observed: observed,
        newName: 'copy.dart',
        reread: () => preview('changed'),
        create: create,
        scopeCurrent: () => current,
      ),
      throwsStateError,
    );
    expect(calls, 0);
    await expectLater(
      duplicateReviewedWorkspaceText(
        observed: observed,
        newName: 'copy.dart',
        reread: () async {
          current = false;
          return observed;
        },
        create: create,
        scopeCurrent: () => current,
      ),
      throwsStateError,
    );
    expect(calls, 0);
    current = true;
    final receipt = await duplicateReviewedWorkspaceText(
      observed: observed,
      newName: 'copy.dart',
      destinationDirectory: 'docs',
      reread: () async => observed,
      create: create,
      scopeCurrent: () => current,
    );
    expect(receipt.relativePath, 'docs/copy.dart');
    expect(calls, 1);
  });

  test(
    'unconfirmed receipt is rejected, never automatically retried',
    () async {
      final observed = await preview('initial');
      var calls = 0;
      await expectLater(
        duplicateReviewedWorkspaceText(
          observed: observed,
          newName: 'copy.dart',
          reread: () async => observed,
          scopeCurrent: () => true,
          create: (path, text) async {
            calls++;
            return MobileWorkspaceTextSaveResult(
              relativePath: path,
              sha256: 'wrong',
              sizeBytes: observed.totalBytes,
            );
          },
        ),
        throwsStateError,
      );
      expect(calls, 1);
    },
  );
}
