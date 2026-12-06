import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';

const mobileStashSelectionLimit = 50;

bool sameMobileStashItem(MobileGitStashItem a, MobileGitStashItem b) =>
    a.oid == b.oid && a.message == b.message;

/// Batch removal is intentionally unavailable for truncated or duplicate
/// catalogs. Git stash indices are mutable; select by full immutable OID.
bool canReviewMobileStashBatch(MobileGitStashState state) =>
    state.canMutate &&
    !state.truncated &&
    state.items.every((item) => MobileGitCommitPreview.validOid(item.oid)) &&
    state.items.map((item) => item.oid.toLowerCase()).toSet().length ==
        state.items.length;

bool sameMobileStashCatalog(
  MobileGitStashState observed,
  MobileGitStashState current,
  List<MobileGitStashItem> expected,
) {
  if (!canReviewMobileStashBatch(current) ||
      observed.workspaceId != current.workspaceId ||
      observed.branch != current.branch ||
      observed.headOid != current.headOid ||
      observed.trackedChanges != current.trackedChanges ||
      expected.length != current.items.length) {
    return false;
  }
  for (var index = 0; index < expected.length; index++) {
    if (!sameMobileStashItem(expected[index], current.items[index])) {
      return false;
    }
  }
  return true;
}

class MobileStashDropReceipt {
  const MobileStashDropReceipt({
    required this.requested,
    required this.confirmed,
    required this.uncertain,
    this.state,
  });
  final int requested;
  final int confirmed;
  final bool uncertain;
  final MobileGitStashState? state;
  bool get complete => requested == confirmed && state != null;
}

/// The existing Host operation verifies branch, HEAD and exact stash OID.
/// A separate fresh catalog comparison prevents silently continuing after
/// changes elsewhere. This is sequential, not an atomic batch transaction.
Future<MobileStashDropReceipt> dropReviewedMobileStashes({
  required MobileGitStashState observed,
  required List<MobileGitStashItem> selected,
  required MobileWorkspaceGitStashClient client,
  required MobileWorkspaceGitStashManageClient manager,
  required bool Function() stillCurrent,
  void Function(int count)? onProgress,
}) async {
  var confirmed = 0;
  var uncertain = false;
  MobileGitStashState? result;
  MobileStashDropReceipt receipt() => MobileStashDropReceipt(
    requested: selected.length,
    confirmed: confirmed,
    uncertain: uncertain,
    state: result,
  );
  if (!canReviewMobileStashBatch(observed) ||
      !client.supportsWorkspaceGitStash ||
      !manager.supportsWorkspaceGitStashManage ||
      selected.isEmpty ||
      selected.length > mobileStashSelectionLimit ||
      selected.map((item) => item.oid).toSet().length != selected.length ||
      selected.any(
        (item) => !observed.items.any((old) => sameMobileStashItem(old, item)),
      )) {
    return receipt();
  }
  final expected = List<MobileGitStashItem>.of(observed.items);
  try {
    for (final item in selected) {
      if (!stillCurrent()) break;
      final fresh = await client.loadWorkspaceGitStashes(observed.workspaceId);
      if (!stillCurrent() ||
          !sameMobileStashCatalog(observed, fresh, expected)) {
        break;
      }
      uncertain = true;
      final next = await manager.dropWorkspaceGitStash(fresh, item.oid);
      if (!stillCurrent()) break;
      expected.removeWhere((entry) => entry.oid == item.oid);
      if (!sameMobileStashCatalog(observed, next, expected)) break;
      uncertain = false;
      confirmed++;
      onProgress?.call(confirmed);
      if (confirmed == selected.length) result = next;
    }
  } on Object {
    // Lost reply or stale catalog: no automatic retry and no next mutation.
  }
  return receipt();
}
