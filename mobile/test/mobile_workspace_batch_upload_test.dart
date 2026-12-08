import 'dart:async';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_batch_upload.dart';
import 'package:alera_mobile/src/features/workbench/infra/prompt_file_picker.dart';
import 'package:flutter_test/flutter_test.dart';

final _digest = 'a' * 64;

class _Fixture {
  final reads = <int>[];
  final reviews = <String>[];
  final uploads = <String>[];
  final updates = <WorkspaceBatchUploadUpdate>[];
  final conflicts = <String>{};
  String? badReview;
  String? failBefore;
  String? failAfter;
  String? badReceipt;
  bool current = true;
  bool stop = false;
  int commits = 0;
  void Function(String)? afterReview;
  void Function(String)? afterProgress;
  void Function(String)? afterCommit;

  WorkspaceUploadCandidate item(int id, String name, {int bytes = 3}) =>
      WorkspaceUploadCandidate(
        id: id,
        name: name,
        source: PromptFile(
          name: name,
          sizeBytes: bytes,
          openRead: () async* {
            reads.add(id);
            if (bytes == 3) yield [0, 255, 128];
          },
        ),
      );

  Future<MobileWorkspaceUploadReview> review({
    required String workspaceId,
    required String relativeDirectory,
    required String name,
    required int sizeBytes,
  }) async {
    reviews.add(name);
    afterReview?.call(name);
    if (conflicts.contains(name)) {
      throw const MobileRuntimeConflictException(
        code: 'mobile_workspace_upload_exists',
        message: 'exists',
      );
    }
    return MobileWorkspaceUploadReview(
      workspaceId: workspaceId,
      relativeDirectory: relativeDirectory,
      name: name == badReview ? 'wrong.bin' : name,
      sizeBytes: sizeBytes,
      token: _digest,
    );
  }

  Future<MobileWorkspaceUploadReceipt> upload({
    required MobileWorkspaceUploadReview review,
    required Stream<List<int>> Function() openRead,
    required bool Function() isCurrent,
    void Function(int, int)? onProgress,
    void Function()? onCommitting,
  }) async {
    uploads.add(review.name);
    if (!isCurrent()) throw const WorkspaceUploadCancelled();
    if (failBefore == review.name) throw StateError('before commit');
    var received = 0;
    await for (final bytes in openRead()) {
      received += bytes.length;
      onProgress?.call(received, review.sizeBytes);
      afterProgress?.call(review.name);
      if (!isCurrent()) throw const WorkspaceUploadCancelled();
    }
    expect(received, review.sizeBytes);
    onCommitting?.call();
    afterCommit?.call(review.name);
    if (failAfter == review.name) throw const WorkspaceUploadUnconfirmed();
    expect(
      isCurrent() || !current,
      isTrue,
      reason: 'User stop must not interrupt publication',
    );
    return MobileWorkspaceUploadReceipt(
      relativePath: badReceipt == review.name ? 'other' : review.relativePath,
      sizeBytes: received,
      sha256: _digest,
    );
  }

  Future<List<WorkspaceBatchReviewRow>> reviewAll(
    List<WorkspaceUploadCandidate> items,
  ) => reviewWorkspaceUploadBatch(
    workspaceId: 'ws',
    directory: 'assets',
    candidates: items,
    review: review,
    isCurrent: () => current,
  );
  Future<List<ReviewedWorkspaceUpload>> plan(
    List<WorkspaceUploadCandidate> items,
  ) async => (await reviewAll(items)).map((row) => row.review!).toList();

  Future<WorkspaceBatchUploadResult> run(List<ReviewedWorkspaceUpload> plan) =>
      runWorkspaceUploadBatch(
        workspaceId: 'ws',
        directory: 'assets',
        reviewed: plan,
        upload: upload,
        isCurrent: () => current,
        shouldStop: () => stop,
        onUpdate: updates.add,
        onCommitAttempted: () => commits++,
      );
}

void main() {
  late _Fixture f;
  setUp(() => f = _Fixture());

  test('review preserves stable IDs, Unicode, empty files and never reads source bytes', () async {
    final items = [
      f.item(9, '照片.jpg'),
      f.item(12, 'empty.bin', bytes: 0),
      f.item(3, 'data.bin'),
    ];
    final plan = await f.plan(items);
    expect(f.reviews, ['照片.jpg', 'empty.bin', 'data.bin']);
    expect(f.reads, isEmpty);
    expect(f.uploads, isEmpty);
    expect(plan.map((item) => item.candidate.id), [9, 12, 3]);
    expect(plan.map((item) => item.review.relativePath), [
      'assets/照片.jpg',
      'assets/empty.bin',
      'assets/data.bin',
    ]);
  });

  test('local case collisions, unsafe paths, duplicate IDs and byte limits fail before RPC', () async {
    final duplicates = [f.item(0, 'Report.bin'), f.item(1, 'report.BIN')];
    expect(
      validateWorkspaceUploadCandidates('assets', duplicates).keys.toSet(),
      {0, 1},
    );
    for (final items in [
      duplicates,
      [f.item(0, '../bad.bin')],
      [f.item(0, '.git')],
      [f.item(0, 'a'), f.item(0, 'b')],
      [f.item(0, 'a', bytes: -1)],
      [f.item(0, 'a', bytes: maxMobileWorkspaceUploadBytes + 1)],
      List.generate(51, (i) => f.item(i, 'file-$i', bytes: 0)),
      List.generate(
        5,
        (i) => f.item(i, 'file-$i', bytes: maxMobileWorkspaceUploadBytes),
      ),
    ]) {
      await expectLater(f.reviewAll(items), throwsArgumentError);
    }
    expect(f.reviews, isEmpty);
    final exact = List.generate(
      4,
      (i) => f.item(i, 'file-$i', bytes: maxMobileWorkspaceUploadBytes),
    );
    expect(
      workspaceBatchUploadBytes(exact),
      maxMobileWorkspaceBatchUploadBytes,
    );
    expect(canReviewWorkspaceUploadBatch('assets', exact), isTrue);
    expect(
      canReviewWorkspaceUploadBatch('../outside', [f.item(0, 'ok')]),
      isFalse,
    );
  });

  test('conflicts are reported per file while all other destinations can be reviewed', () async {
    f.conflicts.add('exists.bin');
    final rows = await f.reviewAll([
      f.item(0, 'a.bin'),
      f.item(1, 'exists.bin'),
      f.item(2, 'b.bin'),
    ]);
    expect(rows.map((row) => row.status), [
      WorkspaceBatchReviewStatus.ready,
      WorkspaceBatchReviewStatus.conflict,
      WorkspaceBatchReviewStatus.ready,
    ]);
    expect(rows[1].review, isNull);
    expect(f.reads, isEmpty);
    final renamed = rows[1].candidate.renamed('different.bin');
    expect(renamed.source, same(rows[1].candidate.source));
    expect(renamed.id, 1);
    expect(
      (await f.reviewAll([renamed])).single.status,
      WorkspaceBatchReviewStatus.ready,
    );
  });

  test('malformed review stops later RPCs, and retirement during review never produces a plan', () async {
    f.badReview = 'b';
    final rows = await f.reviewAll([
      f.item(0, 'a'),
      f.item(1, 'b'),
      f.item(2, 'c'),
    ]);
    expect(rows.map((row) => row.status), [
      WorkspaceBatchReviewStatus.ready,
      WorkspaceBatchReviewStatus.failed,
      WorkspaceBatchReviewStatus.notReviewed,
    ]);
    expect(f.reviews, ['a', 'b']);
    f.afterReview = (_) => f.current = false;
    await expectLater(
      f.reviewAll([f.item(0, 'a'), f.item(1, 'b')]),
      throwsA(isA<WorkspaceUploadCancelled>()),
    );
    expect(f.reviews, ['a', 'b', 'a']);
    expect(f.reads, isEmpty);
  });

  test(
    'success uploads one file at a time and records exact per-file receipts',
    () async {
      final plan = await f.plan([
        f.item(0, 'a'),
        f.item(1, 'zero', bytes: 0),
        f.item(2, 'b'),
      ]);
      final result = await f.run(plan);
      expect(result.reason, WorkspaceBatchStopReason.completed);
      expect(result.confirmedCount, 3);
      expect(f.uploads, ['a', 'zero', 'b']);
      expect(f.reads, [0, 1, 2]);
      expect(f.commits, 3);
      final confirmations = f.updates.where(
        (u) => u.status == WorkspaceBatchUploadStatus.confirmed,
      );
      expect(confirmations.map((u) => u.receipt!.relativePath), [
        'assets/a',
        'assets/zero',
        'assets/b',
      ]);
      expect(confirmations.map((u) => u.acknowledgedBytes), [3, 0, 3]);
    },
  );

  test('a known failure stops at the first failed file and retains earlier confirmed result', () async {
    final plan = await f.plan([f.item(0, 'a'), f.item(1, 'b'), f.item(2, 'c')]);
    f.failBefore = 'b';
    final result = await f.run(plan);
    expect(result.reason, WorkspaceBatchStopReason.failed);
    expect(result.confirmedCount, 1);
    expect(f.uploads, ['a', 'b']);
    expect(f.reads, [0]);
    expect(f.commits, 1);
    expect(f.updates.last.status, WorkspaceBatchUploadStatus.failed);
    f.failBefore = null;
    final remaining = await f.plan(
      plan.skip(1).map((item) => item.candidate).toList(),
    );
    expect((await f.run(remaining)).confirmedCount, 2);
    expect(f.uploads, ['a', 'b', 'b', 'c']);
  });

  test(
    'cancelling during chunk transfer sends no completion or subsequent file',
    () async {
      final plan = await f.plan([f.item(0, 'a'), f.item(1, 'b')]);
      f.afterProgress = (_) => f.stop = true;
      final result = await f.run(plan);
      expect(result.reason, WorkspaceBatchStopReason.cancelled);
      expect(result.confirmedCount, 0);
      expect(f.commits, 0);
      expect(f.uploads, ['a']);
      expect(f.updates.last.status, WorkspaceBatchUploadStatus.cancelled);
    },
  );

  test(
    'stop during publication preserves current receipt then stops next file',
    () async {
      final plan = await f.plan([f.item(0, 'a'), f.item(1, 'b')]);
      f.afterCommit = (_) => f.stop = true;
      final result = await f.run(plan);
      expect(result.reason, WorkspaceBatchStopReason.cancelled);
      expect(result.confirmedCount, 1);
      expect(f.commits, 1);
      expect(f.uploads, ['a']);
      expect(f.updates.last.status, WorkspaceBatchUploadStatus.confirmed);
    },
  );

  test('uncertain completion and invalid receipt are never retried or followed by another file', () async {
    final plan = await f.plan([f.item(0, 'a'), f.item(1, 'b'), f.item(2, 'c')]);
    f.failAfter = 'b';
    final result = await f.run(plan);
    expect(result.reason, WorkspaceBatchStopReason.unconfirmed);
    expect(result.confirmedCount, 1);
    expect(f.commits, 2);
    expect(f.uploads, ['a', 'b']);
    expect(f.updates.last.status, WorkspaceBatchUploadStatus.unconfirmed);
    f.failAfter = null;
    f.badReceipt = 'b';
    final other = await f.run(plan.skip(1).toList());
    expect(other.reason, WorkspaceBatchStopReason.unconfirmed);
    expect(other.confirmedCount, 0);
    expect(f.uploads, ['a', 'b', 'b']);
  });

  test('scope change during publishing is unconfirmed; scope before next file stops', () async {
    final plan = await f.plan([f.item(0, 'a'), f.item(1, 'b')]);
    f.afterCommit = (_) => f.current = false;
    final result = await f.run(plan);
    expect(result.reason, WorkspaceBatchStopReason.unconfirmed);
    expect(f.uploads, ['a']);
    expect(f.updates.last.status, WorkspaceBatchUploadStatus.unconfirmed);
    expect((await f.run(plan)).reason, WorkspaceBatchStopReason.scopeChanged);
    expect(f.uploads, ['a']);
  });

  test('stale candidate/receipt mismatch rejects the complete batch before any upload', () async {
    final plan = await f.plan([f.item(0, 'a')]);
    final changed = ReviewedWorkspaceUpload(
      plan.single.candidate.renamed('b'),
      plan.single.review,
    );
    await expectLater(f.run([changed]), throwsArgumentError);
    expect(f.uploads, isEmpty);
    expect(f.reads, isEmpty);
  });
}
