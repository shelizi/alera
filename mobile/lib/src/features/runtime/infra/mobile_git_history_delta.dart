import 'dart:convert';

import 'package:alera_mobile/src/core/json_payload_fields.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:crypto/crypto.dart';

const mobileGitHistoryDeltaCapability = 'mobileWorkspaceGitHistoryDeltaV1';

/// Reproducible ordered receipt for a freshly traversed prefix.
String mobileGitHistoryOrderFingerprint(
  MobileGitHistorySnapshot snapshot,
  bool truncated,
  Iterable<String> ids,
) => sha256
    .convert(
      utf8.encode(
        'mobile-git-history-delta-v1\n${snapshot.rootsFingerprint}\n'
        '${snapshot.fingerprint}\n${truncated ? 1 : 0}\n${ids.join()}',
      ),
    )
    .toString();

/// Reuse immutable commits only at explicitly confirmed positions in the
/// fresh traversal. The Host's new cursor and metadata replace the old ones.
MobileWorkspaceGitHistory applyMobileGitHistoryDelta(
  MobileWorkspaceGitHistory previous,
  Map<String, Object?> response, {
  required int limit,
}) {
  Never invalid() =>
      throw StateError('Host returned an invalid Git history delta.');
  final known = previous.snapshot;
  final delta = response['historyDelta'];
  final rawCommits = response['commits'];
  if (!previous.paged ||
      previous.unchanged ||
      known == null ||
      known.count != previous.commits.length ||
      limit < 1 ||
      limit > 100 ||
      delta is! Map ||
      delta.length != 3 ||
      delta['base'] is! Map ||
      delta['rows'] is! List ||
      rawCommits is! List ||
      rawCommits.isNotEmpty ||
      response['unchanged'] == true) {
    invalid();
  }
  final base = MobileGitHistorySnapshot.fromJson(asJsonMap(delta['base']));
  final receipt = MobileWorkspaceGitHistory.fromJson(response);
  final proof = receipt.snapshot;
  final truncated = receipt.truncated;
  final cursor = receipt.nextCursor;
  if (!known.matches(base) ||
      !receipt.paged ||
      proof == null ||
      proof.rootsFingerprint == known.rootsFingerprint ||
      proof.count > (known.count + limit).clamp(1, 1000) ||
      truncated == null ||
      receipt.branchScope != previous.branchScope ||
      !sameMobileGitBranch(previous.selectedBranch, receipt.selectedBranch) ||
      !sameMobileGitTag(previous.selectedTag, receipt.selectedTag) ||
      (truncated && proof.count < 1000) != (cursor != null) ||
      (cursor != null && cursor.offset != proof.count)) {
    invalid();
  }
  final edits = delta['rows'] as List;
  if (edits.isEmpty || edits.length > proof.count) invalid();
  final result = <MobileWorkspaceGitCommit>[];
  final used = <int>{};
  final ids = <String>{};
  final oid = RegExp(r'^[0-9a-f]{40}$');
  var newCount = 0;
  void add(MobileWorkspaceGitCommit row) {
    if (!oid.hasMatch(row.id) ||
        !ids.add(row.id) ||
        row.parents.length > 64 ||
        !row.parents.every(oid.hasMatch) ||
        result.length >= proof.count) {
      invalid();
    }
    result.add(row);
  }

  for (final edit in edits) {
    if (edit is List && edit.length == 2 && edit[0] is int && edit[1] is int) {
      final start = edit[0] as int;
      final length = edit[1] as int;
      if (start < 0 ||
          length < 1 ||
          start > previous.commits.length ||
          length > previous.commits.length - start ||
          result.length + length > proof.count) {
        invalid();
      }
      for (var i = start; i < start + length; i++) {
        if (!used.add(i)) invalid();
        add(previous.commits[i]);
      }
    } else if (edit is Map) {
      if (++newCount > limit ||
          edit['id'] is! String ||
          edit['summary'] is! String ||
          edit['message'] is! String ||
          edit['author'] is! String ||
          edit['timestamp'] is! int ||
          edit['parents'] is! List ||
          !(edit['parents'] as List).every((parent) => parent is String)) {
        invalid();
      }
      final row = MobileWorkspaceGitCommit.fromJson(asJsonMap(edit));
      if (previous.commits.any((old) => old.id == row.id)) invalid();
      add(row);
    } else {
      invalid();
    }
  }
  if (used.isEmpty ||
      result.length != proof.count ||
      (receipt.selectedTag != null &&
          result.first.id != receipt.selectedTag!.commitOid) ||
      delta['orderFingerprint'] !=
          mobileGitHistoryOrderFingerprint(
            proof,
            truncated,
            result.map((row) => row.id),
          )) {
    invalid();
  }
  return MobileWorkspaceGitHistory(
    branch: receipt.branch,
    commits: List.unmodifiable(result),
    branchScope: receipt.branchScope,
    refs: receipt.refs,
    truncated: truncated,
    paged: true,
    selectedBranch: receipt.selectedBranch,
    selectedTag: receipt.selectedTag,
    nextCursor: cursor,
    snapshot: proof,
    detachedHead: receipt.detachedHead,
    checkoutSupported: receipt.checkoutSupported,
  );
}
