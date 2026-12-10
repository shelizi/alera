import 'dart:async';

import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/infra/prompt_file_picker.dart';
import 'package:alera_mobile/src/features/workbench/infra/workspace_batch_file_picker.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_upload_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

class _Picker implements WorkspaceBatchFilePicker {
  _Picker(List<String> names) {
    files = [
      for (final name in names)
        PromptFile(
          name: name,
          sizeBytes: 3,
          openRead: () async* {
            reads.add(name);
            yield [0, 255, 128];
          },
        ),
    ];
  }
  late List<PromptFile> files;
  final reads = <String>[];
  int picks = 0;
  @override
  Future<List<PromptFile>> pickFiles() async {
    picks++;
    return files;
  }
}

class _Client implements MobileRuntimeClient {
  final reviews = <String>[];
  final uploads = <String>[];
  final conflicts = <String>{};
  String? failBefore;
  String? failAfter;
  String? waitDuringCommit;
  Completer<void>? publication;
  @override
  bool get supportsWorkspaceUpload => true;

  @override
  Future<MobileWorkspaceUploadReview> reviewWorkspaceUpload({
    required String workspaceId,
    required String relativeDirectory,
    required String name,
    required int sizeBytes,
  }) async {
    expect(workspaceId, 'ws');
    expect(relativeDirectory, 'assets');
    reviews.add(name);
    if (conflicts.contains(name)) {
      throw const MobileRuntimeConflictException(
        code: 'mobile_workspace_upload_exists',
        message: 'exists',
      );
    }
    return MobileWorkspaceUploadReview(
      workspaceId: workspaceId,
      relativeDirectory: relativeDirectory,
      name: name,
      sizeBytes: sizeBytes,
      token: 'a' * 64,
    );
  }

  @override
  Future<MobileWorkspaceUploadReceipt> uploadWorkspaceFile({
    required MobileWorkspaceUploadReview review,
    required Stream<List<int>> Function() openRead,
    required bool Function() isCurrent,
    void Function(int, int)? onProgress,
    void Function()? onCommitting,
  }) async {
    uploads.add(review.name);
    expect(isCurrent(), isTrue);
    if (failBefore == review.name) {
      throw StateError('Failed before publication');
    }
    var received = 0;
    await for (final bytes in openRead()) {
      received += bytes.length;
      onProgress?.call(received, review.sizeBytes);
    }
    if (!isCurrent()) throw const WorkspaceUploadCancelled();
    onCommitting?.call();
    if (waitDuringCommit == review.name) {
      publication = Completer<void>();
      await publication!.future;
    }
    if (!isCurrent() || failAfter == review.name) {
      throw const WorkspaceUploadUnconfirmed();
    }
    return MobileWorkspaceUploadReceipt(
      relativePath: review.relativePath,
      sizeBytes: received,
      sha256: 'b' * 64,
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
  _Picker picker,
  bool Function() current,
  VoidCallback commit,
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
        workspaceBatchFilePickerProvider.overrideWithValue(picker),
      ],
      child: MaterialApp(
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(1.25)),
          child: child!,
        ),
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () => Navigator.of(context).push<void>(
                MaterialPageRoute(
                  builder: (_) => WorkspaceFileUploadScreen(
                    hostId: 'host',
                    workspaceId: 'ws',
                    directory: 'assets',
                    client: client,
                    isCurrent: current,
                    onCommitAttempted: commit,
                  ),
                ),
              ),
              child: const Text('Explorer'),
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  await tester.tap(find.text('Explorer'));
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

Future<void> _choose(WidgetTester tester) async {
  await _tap(tester, find.text('Choose multiple files'));
  expect(find.text('Batch upload'), findsOneWidget);
}

Future<void> _review(WidgetTester tester, {bool remaining = false}) async {
  await _tap(
    tester,
    find.text(remaining ? 'Review remaining files' : 'Review destinations'),
  );
}

void main() {
  testWidgets(
    'native multi-select entry reviews conflicts, renames, excludes and confirms separately at 320dp',
    (tester) async {
      final client = _Client()..conflicts.add('exists.bin');
      final picker = _Picker(['a.bin', 'exists.bin', 'skip.bin']);
      var commits = 0;
      await _mount(tester, client, picker, () => true, () => commits++);
      expect(picker.picks, 0);
      await _choose(tester);
      expect(picker.picks, 1);
      expect(client.reviews, isEmpty);
      expect(picker.reads, isEmpty);
      await _review(tester);
      expect(client.reviews, ['a.bin', 'exists.bin', 'skip.bin']);
      expect(find.text('Name already exists on Host'), findsOneWidget);
      expect(find.byKey(const ValueKey('batch-upload-confirm')), findsNothing);
      expect(picker.reads, isEmpty);
      final rename = find.byKey(const ValueKey('batch-upload-rename-1'));
      await _tap(tester, rename);
      await tester.enterText(
        find.byKey(const ValueKey('batch-upload-name-editor')),
        'renamed.bin',
      );
      await tester.testTextInput.receiveAction(TextInputAction.done);
      await tester.pumpAndSettle();
      expect(find.text('renamed.bin'), findsOneWidget);
      final exclude = find.byKey(const ValueKey('batch-upload-include-2'));
      await _tap(tester, exclude);
      expect(find.text('Excluded'), findsOneWidget);
      await _review(tester);
      expect(client.reviews, [
        'a.bin',
        'exists.bin',
        'skip.bin',
        'a.bin',
        'renamed.bin',
      ]);
      expect(client.uploads, isEmpty);
      expect(picker.reads, isEmpty);
      await _tap(tester, find.text('Upload 2 files'));
      expect(client.uploads, ['a.bin', 'renamed.bin']);
      expect(picker.reads, ['a.bin', 'exists.bin']);
      expect(commits, 2);
      expect(find.text('2 confirmed on Host'), findsOneWidget);
      expect(find.text('Done'), findsOneWidget);
      await _tap(tester, find.text('Done'));
      expect(find.text('Explorer'), findsOneWidget);
      expect(find.text('Upload from device'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'partial success reviews only remaining files and cannot resend confirmed file',
    (tester) async {
      final client = _Client()..failBefore = 'b.bin';
      final picker = _Picker(['a.bin', 'b.bin', 'c.bin']);
      var commits = 0;
      await _mount(tester, client, picker, () => true, () => commits++);
      await _choose(tester);
      await _review(tester);
      await _tap(tester, find.text('Upload 3 files'));
      expect(client.uploads, ['a.bin', 'b.bin']);
      expect(find.text('1 confirmed on Host'), findsOneWidget);
      await _show(tester, find.text('Failed before publication'));
      expect(find.text('Failed before publication'), findsOneWidget);
      await _show(tester, find.text('Not started'));
      expect(find.text('Not started'), findsOneWidget);
      client.failBefore = null;
      await _review(tester, remaining: true);
      expect(client.reviews, ['a.bin', 'b.bin', 'c.bin', 'b.bin', 'c.bin']);
      await _tap(tester, find.text('Upload 2 files'));
      expect(client.uploads, ['a.bin', 'b.bin', 'b.bin', 'c.bin']);
      expect(picker.reads, ['a.bin', 'b.bin', 'c.bin']);
      expect(commits, 3);
      expect(find.text('3 confirmed on Host'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('uncertain publication stops the queue and disables retry', (
    tester,
  ) async {
    final client = _Client()..failAfter = 'b.bin';
    final picker = _Picker(['a.bin', 'b.bin', 'c.bin']);
    await _mount(tester, client, picker, () => true, () {});
    await _choose(tester);
    await _review(tester);
    await _tap(tester, find.text('Upload 3 files'));
    expect(client.uploads, ['a.bin', 'b.bin']);
    expect(find.text('1 confirmed on Host'), findsOneWidget);
    await _show(tester, find.text('Unconfirmed — check Host folder'));
    expect(find.text('Unconfirmed — check Host folder'), findsOneWidget);
    expect(find.byKey(const ValueKey('batch-upload-review')), findsNothing);
    expect(find.text('Done'), findsOneWidget);
    await _tap(tester, find.text('Done'));
    expect(find.text('Explorer'), findsOneWidget);
  });

  testWidgets(
    'stop after publishing keeps the current result without starting another file',
    (tester) async {
      final client = _Client()..waitDuringCommit = 'a.bin';
      final picker = _Picker(['a.bin', 'b.bin']);
      await _mount(tester, client, picker, () => true, () {});
      await _choose(tester);
      await _review(tester);
      await tester.tap(find.text('Upload 2 files'));
      await tester.pump();
      expect(client.publication, isNotNull);
      expect(find.text('Stop after current file'), findsOneWidget);
      await tester.tap(find.text('Stop after current file'));
      await tester.pump();
      client.publication!.complete();
      await tester.pumpAndSettle();
      expect(client.uploads, ['a.bin']);
      expect(find.text('1 confirmed on Host'), findsOneWidget);
      expect(find.text('Review remaining files'), findsOneWidget);
    },
  );

  testWidgets(
    'cancelled or over-limit picker never opens review or reads device bytes',
    (tester) async {
      final client = _Client();
      final picker = _Picker([]);
      await _mount(tester, client, picker, () => true, () {});
      await _tap(tester, find.text('Choose multiple files'));
      expect(find.text('Upload from device'), findsOneWidget);
      picker.files = List.generate(
        51,
        (i) => PromptFile(
          name: 'file-$i',
          sizeBytes: 0,
          openRead: () => const Stream<List<int>>.empty(),
        ),
      );
      await _tap(tester, find.text('Choose multiple files'));
      expect(find.text('Choose up to 50 files at a time.'), findsOneWidget);
      expect(client.reviews, isEmpty);
      expect(client.uploads, isEmpty);
      expect(picker.reads, isEmpty);
    },
  );
}
