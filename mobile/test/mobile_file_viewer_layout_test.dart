import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_text_find_screen.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_content_location.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_content_location_view.dart';
import 'package:crypto/crypto.dart' as crypto;
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

class _Client implements MobileRuntimeClient {
  bool writable = true;
  int reads = 0;
  Completer<MobileWorkspaceFileRange>? pending;
  bool delay = false;
  bool binary = false;
  bool regularCopy = true;
  bool includeDigest = true;
  bool changedDigest = false;
  bool destinationExists = false;
  bool wrongReceipt = false;
  int selects = 0;
  int reviews = 0;
  final copies = <String>[];
  final creates = <String>[];

  @override
  bool get supportsWorkspaceTextEdit => writable;
  @override
  bool get supportsWorkspaceTextCreate => writable;
  @override
  bool get supportsWorkspaceRegularCopy => writable && regularCopy;
  @override
  bool get supportsWorkspaceTextRename => writable;
  @override
  bool get supportsWorkspaceTextMove => writable;
  @override
  bool get supportsWorkspaceTextTrash => writable;
  @override
  bool get supportsWorkspaceNativeTrash => false;
  @override
  bool get supportsWorkspaceCrossVolumeTrash => false;
  @override
  bool get supportsWorkspaceFileDiff => true;
  @override
  bool get supportsWorkspaceGitFileHistory => false;
  @override
  bool get supportsWorkspaceGitFileCompare => false;
  @override
  bool get supportsWorkspaceGitFileLatest => false;
  @override
  bool get supportsWorkspaceGitBlame => false;

  MobileWorkspaceFileRange range(String path) {
    if (binary) {
      return MobileWorkspaceFileRange(
        relativePath: path, offset: 0, nextOffset: 4, totalBytes: 4,
        mimeType: 'application/octet-stream', isText: false, bytes: [80, 75, 3, 4],
      );
    }
    final bytes = utf8.encode('# Heading\n\nReadable body.\n');
    return MobileWorkspaceFileRange(
      relativePath: path,
      offset: 0,
      nextOffset: bytes.length,
      totalBytes: bytes.length,
      mimeType: 'text/markdown',
      isText: true,
      bytes: bytes,
    );
  }

  @override
  Future<MobileWorkspaceFileRange> readWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    String? cwd,
    int offset = 0,
    int length = maxMobileWorkspaceFileRangeBytes,
  }) async {
    reads++;
    if (delay) return (pending = Completer<MobileWorkspaceFileRange>()).future;
    return range(relativePath);
  }

  @override
  Future<MobileWorkspaceDirectoryPage> listWorkspaceDirectory({
    required String workspaceId,
    String relativePath = '',
    int offset = 0,
    int limit = 100,
    bool showHidden = false,
    MobileWorkspaceDirectoryView? view,
  }) async => MobileWorkspaceDirectoryPage(
    items: relativePath.isEmpty
        ? const [
            MobileWorkspaceDirectoryEntry(
              name: 'archive', relativePath: 'archive',
              isDirectory: true, sizeBytes: 0,
            ),
          ]
        : const [],
    nextOffset: relativePath.isEmpty ? 1 : 0,
    hasMore: false,
  );

  @override
  Future<MobileWorkspaceRegularMoveSource> selectWorkspaceRegularCopy({
    required String workspaceId,
    required String relativePath,
  }) async {
    selects++;
    final bytes = range(relativePath).bytes;
    return MobileWorkspaceRegularMoveSource(
      workspaceId: workspaceId,
      relativePath: relativePath,
      sizeBytes: bytes.length,
      token: 'a' * 64,
      sha256: !includeDigest
          ? null
          : changedDigest ? '0' * 64 : crypto.sha256.convert(bytes).toString(),
    );
  }

  @override
  Future<MobileWorkspaceRegularRenameReview> reviewWorkspaceRegularCopy({
    required MobileWorkspaceRegularMoveSource source,
    required String destinationDirectory,
    required String newName,
  }) async {
    reviews++;
    if (destinationExists) throw StateError('Destination already exists.');
    return MobileWorkspaceRegularRenameReview(
      workspaceId: source.workspaceId,
      relativePath: source.relativePath,
      destination: destinationDirectory.isEmpty
          ? newName : '$destinationDirectory/$newName',
      sizeBytes: source.sizeBytes,
      token: 'b' * 64,
    );
  }

  @override
  Future<String> copyWorkspaceRegularFile(
    MobileWorkspaceRegularRenameReview review,
  ) async {
    copies.add(review.destination);
    return wrongReceipt ? 'wrong.md' : review.destination;
  }

  @override
  Future<MobileWorkspaceTextSaveResult> createWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String text,
  }) async {
    creates.add(relativePath);
    final bytes = utf8.encode(text);
    return MobileWorkspaceTextSaveResult(
      relativePath: relativePath,
      sha256: crypto.sha256.convert(bytes).toString(),
      sizeBytes: bytes.length,
    );
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Connection extends HostConnectionController {
  _Connection(this.resolveClient);
  final _Client Function() resolveClient;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => resolveClient();
}

const path = 'docs/agent-capability-matrix.md';

Future<void> _mount(WidgetTester tester, _Client client, {
  String filePath = path,
  int? reviewLine,
  ValueNotifier<_Client>? connection,
}) async {
  tester.view.physicalSize = const Size(320, 640);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(() => connection?.value ?? client),
        ),
      ],
      child: MaterialApp(
        home: WorkspaceFileViewerScreen(
          hostId: 'host',
          workspaceId: 'workspace',
          relativePath: filePath,
          initialReviewLine: reviewLine,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> _chooseCopyDestination(WidgetTester tester) async {
  await tester.tap(find.byTooltip('File actions'));
  await tester.pumpAndSettle();
  await tester.ensureVisible(find.text('Save copy as'));
  await tester.tap(find.text('Save copy as'));
  await tester.pumpAndSettle();
  await tester.enterText(find.byType(TextFormField), 'copy.md');
  await tester.tap(find.text('Choose folder'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('archive'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('Select this folder'));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets(
    'file search preserves the query and selected match across locales',
    (tester) async {
      final language = ValueNotifier<Locale>(const Locale('en'));
      addTearDown(language.dispose);
      await tester.pumpWidget(
        ValueListenableBuilder<Locale>(
          valueListenable: language,
          builder: (_, value, _) => MaterialApp(
            locale: value,
            supportedLocales: const [Locale('en'), Locale('ja')],
            localizationsDelegates: GlobalMaterialLocalizations.delegates,
            home: const MobileWorkspaceTextFindScreen(
              relativePath: 'src/{line}.dart',
              text: 'needle\nneedle',
              truncated: false,
            ),
          ),
        ),
      );
      await tester.enterText(find.byType(EditableText), 'needle');
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Next match'));
      await tester.pumpAndSettle();
      expect(find.text('2 / 2'), findsOneWidget);
      language.value = const Locale('ja');
      await tester.pumpAndSettle();
      expect(find.text('ファイル内を検索'), findsOneWidget);
      expect(find.text('2 行 · 1 列'), findsOneWidget);
      expect(
        tester.widget<EditableText>(find.byType(EditableText)).controller.text,
        'needle',
      );
      expect(find.text('2 / 2'), findsOneWidget);
      await tester.tap(find.byTooltip('次の一致'));
      await tester.pumpAndSettle();
      expect(find.text('1 / 2'), findsOneWidget);
    },
  );

  test('review line selection preserves CRLF, blank lines and UTF-16 offsets', () {
    const preview = MobileWorkspaceTextPreview(
      relativePath: 'src/a.txt', text: '😀\r\n\r\nlast\n', isText: true,
      totalBytes: 13, truncated: false, mimeType: 'text/plain',
    );
    expect(locateMobileWorkspaceReviewLine(preview, 1), const TextSelection(baseOffset: 0, extentOffset: 2));
    expect(locateMobileWorkspaceReviewLine(preview, 2), const TextSelection.collapsed(offset: 4));
    expect(locateMobileWorkspaceReviewLine(preview, 3), const TextSelection(baseOffset: 6, extentOffset: 10));
    expect(locateMobileWorkspaceReviewLine(preview, 4), const TextSelection.collapsed(offset: 11));
    expect(locateMobileWorkspaceReviewLine(preview, 5), isNull);
    expect(locateMobileWorkspaceReviewLine(preview, 0), isNull);
    const truncated = MobileWorkspaceTextPreview(
      relativePath: 'src/a.txt', text: 'partial', isText: true,
      totalBytes: 100, truncated: true, mimeType: 'text/plain',
    );
    expect(locateMobileWorkspaceReviewLine(truncated, 1), isNull);
  });

  testWidgets('review location edit passes the precise current-line selection', (tester) async {
    TextSelection? selected;
    const preview = MobileWorkspaceTextPreview(
      relativePath: 'src/a.txt', text: 'first\nsecond\nthird', isText: true,
      totalBytes: 18, truncated: false, mimeType: 'text/plain',
    );
    await tester.pumpWidget(MaterialApp(home: Scaffold(body:
      MobileWorkspaceContentLocationView.reviewLine(
        preview: preview, reviewLine: 2, openFile: () {},
        editSelection: (value) => selected = value,
      ),
    )));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Edit at review line'));
    expect(selected, const TextSelection(baseOffset: 6, extentOffset: 12));
  });


  testWidgets('PR comment jumps to the current file line, not a search match', (
    tester,
  ) async {
    final client = _Client()..writable = false;
    await _mount(tester, client, reviewLine: 3);
    expect(find.text('Current file · Line 3'), findsOneWidget);
    expect(
      find.byKey(const ValueKey('workspace-review-located-line')),
      findsOneWidget,
    );
    expect(find.text('Readable body.'), findsOneWidget);
    expect(
      find.textContaining('content may differ from the PR revision'),
      findsOneWidget,
    );
    expect(find.byTooltip('Edit at review line'), findsNothing);
    expect(tester.takeException(), isNull);
    await tester.tap(find.byTooltip('Open full file'));
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('workspace-review-located-line')),
      findsNothing,
    );
    expect(client.reads, 1);
  });

  testWidgets('missing review line does not navigate to a nearby line', (
    tester,
  ) async {
    final client = _Client()..writable = false;
    await _mount(tester, client, reviewLine: 100);
    expect(
      find.textContaining('The review line is unavailable'),
      findsOneWidget,
    );
    expect(
      find.byKey(const ValueKey('workspace-review-located-line')),
      findsNothing,
    );
    await tester.tap(find.text('Open current file'));
    await tester.pumpAndSettle();
    expect(find.textContaining('The review line is unavailable'), findsNothing);
    expect(client.reads, 1);
  });

  test('regular source digest is optional for legacy Hosts but strictly validated', () {
    final response = <String, Object?>{
      'workspaceId': 'workspace',
      'relativePath': path,
      'sizeBytes': 12,
      'token': 'a' * 64,
    };
    expect(MobileWorkspaceRegularMoveSource.fromJson(response).sha256, isNull);
    expect(MobileWorkspaceRegularMoveSource.fromJson({
      ...response, 'sha256': 'b' * 64,
    }).sha256, 'b' * 64);
    expect(() => MobileWorkspaceRegularMoveSource.fromJson({
      ...response, 'sha256': 'bad',
    }), throwsFormatException);
    expect(() => MobileWorkspaceRegularMoveSource.fromJson({
      ...response, 'sha256': 12,
    }), throwsFormatException);
  });

  testWidgets('preview copy cannot confirm after connection replacement', (tester) async {
    final client = _Client();
    final replacement = _Client();
    final connection = ValueNotifier(client);
    addTearDown(connection.dispose);
    await _mount(tester, client, connection: connection);
    await _chooseCopyDestination(tester);
    expect(find.text('Confirm file copy'), findsOneWidget);
    final container = ProviderScope.containerOf(
      tester.element(find.byType(WorkspaceFileViewerScreen)),
    );
    connection.value = replacement;
    container.invalidate(hostConnectionControllerProvider('host'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Create copy'));
    await tester.pumpAndSettle();
    expect(client.reviews, 1);
    expect(client.copies, isEmpty);
    expect(client.creates, isEmpty);
    expect(replacement.copies, isEmpty);
    expect(replacement.creates, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('save preview copy uses reviewed Host copy without downloading again', (tester) async {
    final client = _Client();
    await _mount(tester, client);
    await _chooseCopyDestination(tester);
    expect(find.text('Confirm file copy'), findsOneWidget);
    expect(find.text('To: /archive/copy.md'), findsOneWidget);
    expect(client.selects, 1);
    expect(client.reviews, 1);
    expect(client.copies, isEmpty);
    await tester.tap(find.text('Create copy'));
    await tester.pumpAndSettle();
    expect(client.copies, ['archive/copy.md']);
    expect(client.creates, isEmpty);
    expect(client.reads, 1);
    expect(find.text('Copied archive/copy.md'), findsOneWidget);
    expect(find.byTooltip('File actions'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('older Host without source digest copies only verified text', (tester) async {
    final client = _Client()..includeDigest = false;
    await _mount(tester, client);
    await _chooseCopyDestination(tester);
    expect(client.selects, 1);
    expect(client.reviews, 0);
    await tester.tap(find.text('Create copy'));
    await tester.pumpAndSettle();
    expect(client.copies, isEmpty);
    expect(client.creates, ['archive/copy.md']);
    expect(client.reads, 2);
    expect(tester.takeException(), isNull);
  });

  testWidgets('changed source digest blocks the copy even at the same size', (tester) async {
    final client = _Client()..changedDigest = true;
    await _mount(tester, client);
    await _chooseCopyDestination(tester);
    expect(find.text('Confirm file copy'), findsNothing);
    expect(client.selects, 1);
    expect(client.reviews, 0);
    expect(client.copies, isEmpty);
    expect(client.creates, isEmpty);
    expect(find.text('Cannot review copy. Reload the source or choose another destination.'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('occupied destination cannot be copied over', (tester) async {
    final client = _Client()..destinationExists = true;
    await _mount(tester, client);
    await _chooseCopyDestination(tester);
    expect(find.text('Confirm file copy'), findsNothing);
    expect(client.reviews, 1);
    expect(client.copies, isEmpty);
    expect(client.creates, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('cancelling copy review does not mutate the workspace', (tester) async {
    final client = _Client();
    await _mount(tester, client);
    await _chooseCopyDestination(tester);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(client.reviews, 1);
    expect(client.copies, isEmpty);
    expect(client.creates, isEmpty);
    expect(find.byTooltip('File actions'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('unexpected copy receipt never reports success or retries', (tester) async {
    final client = _Client()..wrongReceipt = true;
    await _mount(tester, client);
    await _chooseCopyDestination(tester);
    await tester.tap(find.text('Create copy'));
    await tester.pumpAndSettle();
    expect(client.copies, ['archive/copy.md']);
    expect(client.creates, isEmpty);
    expect(find.text('Copy not confirmed. Refresh before retrying.'), findsOneWidget);
    expect(find.text('Copied archive/copy.md'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('unsupported binary viewer offers system export without downloading automatically', (tester) async {
    final client = _Client()..binary = true;
    await _mount(tester, client, filePath: 'docs/report.docx');
    expect(find.text('This binary file type cannot be previewed.'), findsOneWidget);
    expect(find.text('Download / open with system'), findsOneWidget);
    expect(client.reads, 1);
    await tester.tap(find.text('Download / open with system'));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('workspace-export-download')), findsOneWidget);
    expect(find.text('report.docx'), findsOneWidget);
    expect(client.reads, 1);
  });
  testWidgets(
    'compact viewer exposes text immediately and secondary actions only in menu',
    (tester) async {
      final client = _Client();
      await _mount(tester, client);
      final body = find.byType(SelectableText);
      expect(body, findsOneWidget);
      final top = tester.getTopLeft(body).dy;
      expect(top, lessThan(170));
      expect(find.byTooltip('Find in file'), findsOneWidget);
      expect(find.byTooltip('Edit text'), findsOneWidget);
      expect(find.text('Rename file'), findsNothing);
      expect(find.text('Move to folder'), findsNothing);
      expect(find.text('Move to recovery'), findsNothing);
      expect(find.text('Source'), findsOneWidget);
      await tester.tap(find.text('Source'));
      await tester.pumpAndSettle();
      expect(find.text('Preview'), findsOneWidget);
      expect(
        tester.widget<SelectableText>(body).data,
        '# Heading\n\nReadable body.\n',
      );
      expect(client.reads, 1);
      await tester.tap(find.byTooltip('File actions'));
      await tester.pumpAndSettle();
      expect(find.text('Rename file'), findsOneWidget);
      expect(find.text('Duplicate text file'), findsOneWidget);
      expect(find.text('Move to folder'), findsOneWidget);
      expect(find.text('Move to recovery'), findsOneWidget);
      expect(find.text('View Git Changes'), findsOneWidget);
      expect(find.text('Copy relative path'), findsOneWidget);
      client.delay = true;
      await tester.tap(find.text('Reload file'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      expect(client.reads, 2);
      expect(find.byTooltip('Edit text'), findsNothing);
      expect(find.byTooltip('Find in file'), findsNothing);
      client.pending!.complete(client.range(path));
      await tester.pumpAndSettle();
      expect(find.byTooltip('Edit text'), findsOneWidget);
      expect(find.text('Preview'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('read-only host has no mutation actions', (tester) async {
    final client = _Client()..writable = false;
    await _mount(tester, client);
    expect(find.byTooltip('Edit text'), findsNothing);
    expect(find.byTooltip('Find in file'), findsOneWidget);
    await tester.tap(find.byTooltip('File actions'));
    await tester.pumpAndSettle();
    expect(find.text('Rename file'), findsNothing);
    expect(find.text('Duplicate text file'), findsNothing);
    expect(find.text('Save copy as'), findsNothing);
    expect(find.text('Move to folder'), findsNothing);
    expect(find.text('Move to recovery'), findsNothing);
    expect(find.text('Reload file'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}
