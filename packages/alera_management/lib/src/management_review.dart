import 'management_agent_client.dart';
import 'management_assignment.dart';
import 'management_room.dart';

/// A worktree someone wants to look at from a chat.
class ManagementReviewTarget {
  const ManagementReviewTarget({
    required this.workspaceId,
    this.workspaceInstanceId = '',
    this.workspaceName = '',
    this.projectId = '',
    this.assignmentId,
    this.messageId,
  });

  static ManagementReviewTarget? fromJson(Object? json) => switch (json) {
    {'projectId': final String project, 'workspaceId': final String workspace}
        when workspace.isNotEmpty =>
      ManagementReviewTarget(
        projectId: project,
        workspaceId: workspace,
        workspaceInstanceId: json['workspaceInstanceId'] as String? ?? '',
        workspaceName: json['workspaceName'] as String? ?? '',
      ),
    _ => null,
  };

  /// What [message] is about: a worktree a Bot shows, or that of [work]. Null
  /// when there is none. The changes in [message] stay those of its report.
  static ManagementReviewTarget? of(
    ManagementRoomMessage message,
    ManagementAssignment? work,
  ) {
    if (message.shows case final shown?) return shown;
    if (work == null || work.workspaceId.isEmpty) return null;
    return ManagementReviewTarget(
      projectId: work.projectId,
      workspaceId: work.workspaceId,
      workspaceInstanceId: work.workspaceInstanceId,
      workspaceName: work.workspaceName,
      assignmentId: work.id,
      messageId: message.changes == null ? null : message.id,
    );
  }

  final String workspaceId;
  final String workspaceInstanceId;
  final String workspaceName;
  final String projectId;

  /// The work whose own changes can be shown.
  final String? assignmentId;

  /// The report whose changes are meant, instead of the newest.
  final String? messageId;

  /// The same worktree and work open the same page.
  String get id =>
      [workspaceId, workspaceInstanceId, ?assignmentId, ?messageId].join(':');
}

enum ManagementReviewState {
  ready,

  /// The worktree was removed, or another one took its place.
  gone,
  noGit,
  failed,
}

/// A changed file, and its difference when the Host sent it along.
typedef ManagementReviewFile = ({
  ManagementFileChange change,
  String? patch,
  bool truncated,
});

/// What can be looked at in a worktree.
class ManagementReview {
  const ManagementReview({
    required this.state,
    this.projectId = '',
    this.projectName = '',
    this.workspaceId = '',
    this.workspaceInstanceId = '',
    this.workspaceName = '',
    this.branch,
    this.head,
    this.baseName,
    this.mergeBase,
    this.onBase = false,
    this.work,
    this.workFiles = const [],
    this.workMessageId,
  });

  factory ManagementReview.fromJson(ManagementJson json) {
    String text(String key) => json[key] as String? ?? '';
    final base = json['base'];
    final work = json['work'];
    return ManagementReview(
      state: ManagementReviewState.values.firstWhere(
        (state) => state.name == json['state'],
        orElse: () => ManagementReviewState.failed,
      ),
      projectId: text('projectId'),
      projectName: text('projectName'),
      workspaceId: text('workspaceId'),
      workspaceInstanceId: text('workspaceInstanceId'),
      workspaceName: text('workspaceName'),
      branch: json['branch'] as String?,
      head: json['head'] as String?,
      baseName: base is Map ? base['name'] as String? : null,
      mergeBase: base is Map ? base['mergeBase'] as String? : null,
      onBase: json['onBase'] == true,
      work: ManagementRoomChanges.fromJson(work),
      workMessageId: work is Map ? work['messageId'] as String? : null,
      workFiles: [
        if (work is Map)
          for (final file in managementItems(work['files']))
            if (file['diff'] is String)
              for (final change in ManagementFileChange.listFrom([
                file,
              ], limit: 1))
                (
                  change: change,
                  patch: file['diff'] as String,
                  truncated: file['truncated'] == true,
                ),
      ],
    );
  }

  final ManagementReviewState state;
  final String projectId;
  final String projectName;
  final String workspaceId;
  final String workspaceInstanceId;
  final String workspaceName;

  /// Null while no branch is checked out.
  final String? branch;

  /// Null before the first commit.
  final String? head;

  /// What the branch is compared with, and where it began.
  final String? baseName;
  final String? mergeBase;

  /// The worktree is on the base branch itself.
  final bool onBase;

  /// What the work changed. Null when nobody knows.
  final ManagementRoomChanges? work;

  /// The differences of work that is not reported yet.
  final List<ManagementReviewFile> workFiles;

  /// The report that keeps the differences otherwise.
  final String? workMessageId;
}

/// Only while the features of the room name `review`.
extension ManagementReviewRequests on ManagementAgentClient {
  Future<ManagementReview> roomReview(ManagementReviewTarget target) async =>
      ManagementReview.fromJson(
        await request('roomReview', {
          'workspaceId': target.workspaceId,
          if (target.workspaceInstanceId.isNotEmpty)
            'workspaceInstanceId': target.workspaceInstanceId,
          'assignmentId': ?target.assignmentId,
          'messageId': ?target.messageId,
        }),
      );
}
