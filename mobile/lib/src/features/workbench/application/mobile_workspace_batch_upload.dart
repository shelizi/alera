import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_filename.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_workspace_directory_places_repository.dart';
import 'package:alera_mobile/src/features/workbench/infra/prompt_file_picker.dart';

/// Stable local ID distinguishes two device files with the same display name.
class WorkspaceUploadCandidate {
  const WorkspaceUploadCandidate({
    required this.id,
    required this.source,
    required this.name,
  });
  final int id;
  final PromptFile source;
  final String name;

  WorkspaceUploadCandidate renamed(String name) =>
      WorkspaceUploadCandidate(id: id, source: source, name: name);
}

class ReviewedWorkspaceUpload {
  const ReviewedWorkspaceUpload(this.candidate, this.review);
  final WorkspaceUploadCandidate candidate;
  final MobileWorkspaceUploadReview review;
}

enum WorkspaceBatchReviewStatus { ready, conflict, failed, notReviewed }

class WorkspaceBatchReviewRow {
  const WorkspaceBatchReviewRow(this.candidate, this.status, [this.review]);
  final WorkspaceUploadCandidate candidate;
  final WorkspaceBatchReviewStatus status;
  final ReviewedWorkspaceUpload? review;
}

typedef WorkspaceUploadReviewer = Future<MobileWorkspaceUploadReview> Function({
  required String workspaceId,
  required String relativeDirectory,
  required String name,
  required int sizeBytes,
});

typedef WorkspaceUploadSender = Future<MobileWorkspaceUploadReceipt> Function({
  required MobileWorkspaceUploadReview review,
  required Stream<List<int>> Function() openRead,
  required bool Function() isCurrent,
  void Function(int, int)? onProgress,
  void Function()? onCommitting,
});

String workspaceUploadDestination(String directory, String name) =>
    directory.isEmpty ? name : '$directory/$name';

/// All currently included candidates must be valid before requesting reviews.
/// Validation is also repeated by the Host; no device path is sent.
Map<int, String> validateWorkspaceUploadCandidates(
  String directory,
  List<WorkspaceUploadCandidate> candidates,
) {
  final issues = <int, String>{};
  final names = <String, List<int>>{};
  for (final item in candidates) {
    final name = item.name;
    if (!isSafeMobileWorkspaceFileName(name) ||
        utf8.encode(name).length > 255 ||
        !validWorkspaceDirectoryPlace(
          workspaceUploadDestination(directory, name),
        )) {
      issues[item.id] = 'Enter a safe filename';
    } else {
      (names[name.toLowerCase()] ??= []).add(item.id);
    }
    if (item.source.sizeBytes < 0 ||
        item.source.sizeBytes > maxMobileWorkspaceUploadBytes) {
      issues[item.id] = 'File exceeds 64 MiB or is unavailable';
    }
  }
  for (final ids in names.values.where((ids) => ids.length > 1)) {
    for (final id in ids) {
      issues.putIfAbsent(
        id,
        () => 'Name is also used by another selected file',
      );
    }
  }
  return issues;
}

int workspaceBatchUploadBytes(Iterable<WorkspaceUploadCandidate> candidates) =>
    candidates.fold(
      0,
      (sum, item) =>
          sum +
          item.source.sizeBytes.clamp(0, maxMobileWorkspaceUploadBytes + 1),
    );

bool canReviewWorkspaceUploadBatch(
  String directory,
  List<WorkspaceUploadCandidate> candidates,
) =>
    validWorkspaceDirectoryPlace(directory) &&
    candidates.isNotEmpty &&
    candidates.length <= maxMobileWorkspaceBatchUploadFiles &&
    candidates.map((item) => item.id).toSet().length == candidates.length &&
    workspaceBatchUploadBytes(candidates) <=
        maxMobileWorkspaceBatchUploadBytes &&
    validateWorkspaceUploadCandidates(directory, candidates).isEmpty;

bool _validReview(
  String workspaceId,
  String directory,
  WorkspaceUploadCandidate candidate,
  MobileWorkspaceUploadReview review,
) =>
    review.workspaceId == workspaceId &&
    review.relativeDirectory == directory &&
    review.name == candidate.name &&
    review.sizeBytes == candidate.source.sizeBytes &&
    RegExp(r'^[a-f0-9]{64}$').hasMatch(review.token);

/// Review metadata sequentially, returning conflicts per file. A transport or
/// malformed response stops review rather than querying the rest on a stale
/// connection. Never opens a source stream.
Future<List<WorkspaceBatchReviewRow>> reviewWorkspaceUploadBatch({
  required String workspaceId,
  required String directory,
  required List<WorkspaceUploadCandidate> candidates,
  required WorkspaceUploadReviewer review,
  required bool Function() isCurrent,
  void Function(WorkspaceBatchReviewRow)? onRow,
}) async {
  final snapshot = List<WorkspaceUploadCandidate>.unmodifiable(candidates);
  if (!canReviewWorkspaceUploadBatch(directory, snapshot)) {
    throw ArgumentError('Invalid batch selection');
  }
  final rows = <WorkspaceBatchReviewRow>[];
  var stopped = false;
  for (final candidate in snapshot) {
    if (!isCurrent()) throw const WorkspaceUploadCancelled();
    WorkspaceBatchReviewRow result;
    if (stopped) {
      result = WorkspaceBatchReviewRow(
        candidate,
        WorkspaceBatchReviewStatus.notReviewed,
      );
    } else {
      try {
        final response = await review(
          workspaceId: workspaceId,
          relativeDirectory: directory,
          name: candidate.name,
          sizeBytes: candidate.source.sizeBytes,
        );
        if (!isCurrent()) throw const WorkspaceUploadCancelled();
        if (!_validReview(workspaceId, directory, candidate, response)) {
          throw const FormatException('Unexpected batch review receipt');
        }
        result = WorkspaceBatchReviewRow(
          candidate,
          WorkspaceBatchReviewStatus.ready,
          ReviewedWorkspaceUpload(candidate, response),
        );
      } on WorkspaceUploadCancelled {
        rethrow;
      } on MobileRuntimeConflictException catch (error) {
        if (!isCurrent()) throw const WorkspaceUploadCancelled();
        if (error.code == 'mobile_workspace_upload_exists') {
          result = WorkspaceBatchReviewRow(
            candidate,
            WorkspaceBatchReviewStatus.conflict,
          );
        } else {
          result = WorkspaceBatchReviewRow(
            candidate,
            WorkspaceBatchReviewStatus.failed,
          );
          stopped = true;
        }
      } on Object {
        if (!isCurrent()) throw const WorkspaceUploadCancelled();
        result = WorkspaceBatchReviewRow(
          candidate,
          WorkspaceBatchReviewStatus.failed,
        );
        stopped = true;
      }
    }
    rows.add(result);
    onRow?.call(result);
  }
  if (!isCurrent()) throw const WorkspaceUploadCancelled();
  return List.unmodifiable(rows);
}

enum WorkspaceBatchUploadStatus {
  uploading,
  publishing,
  confirmed,
  cancelled,
  failed,
  unconfirmed,
}

class WorkspaceBatchUploadUpdate {
  const WorkspaceBatchUploadUpdate(
    this.candidate,
    this.status, {
    this.acknowledgedBytes = 0,
    this.receipt,
  });
  final WorkspaceUploadCandidate candidate;
  final WorkspaceBatchUploadStatus status;
  final int acknowledgedBytes;
  final MobileWorkspaceUploadReceipt? receipt;
}

enum WorkspaceBatchStopReason {
  completed,
  cancelled,
  scopeChanged,
  failed,
  unconfirmed,
}

class WorkspaceBatchUploadResult {
  const WorkspaceBatchUploadResult({
    required this.reason,
    required this.confirmedCount,
  });
  final WorkspaceBatchStopReason reason;
  final int confirmedCount;
}

/// One reservation at a time. Confirmed files are never rolled back. Cancel
/// during transfer retires the current file; during publication it stops
/// after the current result. A possibly published file always stops the batch.
Future<WorkspaceBatchUploadResult> runWorkspaceUploadBatch({
  required String workspaceId,
  required String directory,
  required List<ReviewedWorkspaceUpload> reviewed,
  required WorkspaceUploadSender upload,
  required bool Function() isCurrent,
  required bool Function() shouldStop,
  required void Function(WorkspaceBatchUploadUpdate) onUpdate,
  required void Function() onCommitAttempted,
}) async {
  final snapshot = List<ReviewedWorkspaceUpload>.unmodifiable(reviewed);
  final candidates = snapshot.map((item) => item.candidate).toList();
  if (!canReviewWorkspaceUploadBatch(directory, candidates) ||
      snapshot.any(
        (item) =>
            !_validReview(workspaceId, directory, item.candidate, item.review),
      )) {
    throw ArgumentError('Invalid or stale batch review');
  }

  var confirmed = 0;
  WorkspaceBatchUploadResult result(WorkspaceBatchStopReason reason) =>
      WorkspaceBatchUploadResult(reason: reason, confirmedCount: confirmed);

  for (final item in snapshot) {
    if (!isCurrent()) return result(WorkspaceBatchStopReason.scopeChanged);
    if (shouldStop()) return result(WorkspaceBatchStopReason.cancelled);
    final candidate = item.candidate;
    var publishing = false;
    var acknowledged = 0;
    bool current() => isCurrent() && (publishing || !shouldStop());
    void update(
      WorkspaceBatchUploadStatus status, {
      MobileWorkspaceUploadReceipt? receipt,
    }) => onUpdate(
      WorkspaceBatchUploadUpdate(
        candidate,
        status,
        acknowledgedBytes: acknowledged,
        receipt: receipt,
      ),
    );
    update(WorkspaceBatchUploadStatus.uploading);
    try {
      final receipt = await upload(
        review: item.review,
        openRead: candidate.source.openRead,
        isCurrent: current,
        onProgress: (bytes, total) {
          if (!current()) return;
          if (publishing ||
              total != candidate.source.sizeBytes ||
              bytes < acknowledged ||
              bytes > total) {
            throw const FormatException('Invalid batch progress');
          }
          acknowledged = bytes;
          update(WorkspaceBatchUploadStatus.uploading);
        },
        onCommitting: () {
          if (!current()) throw const WorkspaceUploadCancelled();
          if (publishing) {
            throw const FormatException('Duplicate publication attempt');
          }
          publishing = true;
          onCommitAttempted();
          update(WorkspaceBatchUploadStatus.publishing);
        },
      );
      if (!publishing ||
          !isCurrent() ||
          receipt.relativePath != item.review.relativePath ||
          receipt.sizeBytes != candidate.source.sizeBytes ||
          !RegExp(r'^[a-f0-9]{64}$').hasMatch(receipt.sha256)) {
        throw const WorkspaceUploadUnconfirmed();
      }
      acknowledged = receipt.sizeBytes;
      confirmed++;
      update(WorkspaceBatchUploadStatus.confirmed, receipt: receipt);
    } on WorkspaceUploadUnconfirmed {
      update(WorkspaceBatchUploadStatus.unconfirmed);
      return result(WorkspaceBatchStopReason.unconfirmed);
    } on Object {
      if (publishing) {
        update(WorkspaceBatchUploadStatus.unconfirmed);
        return result(WorkspaceBatchStopReason.unconfirmed);
      }
      if (!isCurrent() || shouldStop()) {
        update(WorkspaceBatchUploadStatus.cancelled);
        return result(
          isCurrent()
              ? WorkspaceBatchStopReason.cancelled
              : WorkspaceBatchStopReason.scopeChanged,
        );
      }
      update(WorkspaceBatchUploadStatus.failed);
      return result(WorkspaceBatchStopReason.failed);
    }
  }
  return result(WorkspaceBatchStopReason.completed);
}
