import 'package:alera_mobile/src/features/runtime/domain/workspace_tab_summary.dart';

enum MobileTabCloseScope { others, right }

const mobileBatchTabLimit = 100;

/// Never construct an attachment for a background tab just to close it.
/// Transferred/automation-owned tabs and local unsent work require an
/// individual workflow. A missing revision cannot establish an observation.
bool canBatchCloseMobileTab(
  WorkspaceTabSummary tab,
  Set<String> protectedIds,
) =>
    !tab.isPinned &&
    !protectedIds.contains(tab.id) &&
    !tab.hasTransferEvidence &&
    tab.payload['automationOwned'] != true &&
    (!tab.payload.containsKey('pinned') || tab.payload['pinned'] is bool) &&
    tab.updatedAtRevision != null &&
    DateTime.tryParse(tab.updatedAtRevision!) != null &&
    (!tab.isTerminal ||
        (tab.payload['terminalSessionId'] is String &&
            tab.terminalSessionId.trim().isNotEmpty)) &&
    const {
      'terminal',
      'markdownViewer',
      'gitDiff',
      'gitHistory',
      'webPreview',
    }.contains(tab.kind);

class MobileTabClosePlan {
  const MobileTabClosePlan({
    required this.anchor,
    required this.targets,
    required this.skipped,
    required this.scope,
  });
  final MobileTabCloseScope scope;
  final WorkspaceTabSummary anchor;
  final List<WorkspaceTabSummary> targets;
  final int skipped;
}

/// Same pinned-first strip order as the visible tabs, never Host raw order.
MobileTabClosePlan? planMobileTabClose({
  required List<WorkspaceTabSummary> orderedTabs,
  required String anchorId,
  required String workspaceId,
  required MobileTabCloseScope scope,
  required Set<String> protectedIds,
}) {
  final ids = <String>{};
  if (orderedTabs.any(
    (tab) => tab.workspaceId != workspaceId || !ids.add(tab.id),
  )) {
    return null;
  }
  final index = orderedTabs.indexWhere((tab) => tab.id == anchorId);
  if (index < 0) return null;
  final candidates = switch (scope) {
    MobileTabCloseScope.others => orderedTabs.where(
      (tab) => tab.id != anchorId,
    ),
    MobileTabCloseScope.right => orderedTabs.skip(index + 1),
  };
  final targets = <WorkspaceTabSummary>[];
  var skipped = 0;
  for (final tab in candidates) {
    if (canBatchCloseMobileTab(tab, protectedIds) &&
        targets.length < mobileBatchTabLimit) {
      targets.add(tab);
    } else {
      skipped++;
    }
  }
  return MobileTabClosePlan(
    anchor: orderedTabs[index],
    targets: List.unmodifiable(targets),
    skipped: skipped,
    scope: scope,
  );
}

/// A fresh list is checked immediately before *each* close, not just once
/// before the confirmation. Do not substitute a newer revision as proof.
bool matchesMobileTabCloseObservation(
  WorkspaceTabSummary expected,
  WorkspaceTabSummary actual,
) =>
    expected.id == actual.id &&
    expected.workspaceId == actual.workspaceId &&
    expected.kind == actual.kind &&
    expected.updatedAtRevision == actual.updatedAtRevision &&
    expected.title == actual.title &&
    expected.terminalSessionId == actual.terminalSessionId &&
    expected.payload['filePath'] == actual.payload['filePath'] &&
    expected.payload['agentTitleConversationId'] ==
        actual.payload['agentTitleConversationId'] &&
    expected.isPinned == actual.isPinned &&
    !actual.hasTransferEvidence;
