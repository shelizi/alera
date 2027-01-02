import 'management_assignment.dart';

enum ManagementSentState { sending, sent, pasted, failed, unknown }

/// What became of the words after the user pressed the button, once.
typedef ManagementSentWords = ({
  DateTime? at,
  String by,
  ManagementSentState state,
  String? problem,
});

/// The Agent in a Terminal that a question card is about.
final class ManagementQuestionAgent {
  const ManagementQuestionAgent({
    required this.projectId,
    required this.projectName,
    required this.workspaceId,
    required this.workspaceName,
    required this.tabId,
    required this.title,
    this.agentType,
    this.send,
    this.sent,
  });

  final String projectId;
  final String projectName;
  final String workspaceId;
  final String workspaceName;
  final String tabId;
  final String title;
  final String? agentType;

  /// The exact words that a press of the user types there.
  final String? send;
  final ManagementSentWords? sent;

  static ManagementQuestionAgent? fromJson(Object? json) {
    if (json case {
      'projectId': final String projectId,
      'workspaceId': final String workspaceId,
      'tabId': final String tabId,
    }) {
      if (json['send'] != null && json['send'] is! String) return null;
      return ManagementQuestionAgent(
        projectId: projectId,
        projectName: json['projectName'] as String? ?? '',
        workspaceId: workspaceId,
        workspaceName: json['workspaceName'] as String? ?? '',
        tabId: tabId,
        title: json['title'] as String? ?? '',
        agentType: json['agentType'] as String?,
        // No words means a card that sends nothing.
        send: switch (json['send']) {
          final String words when words.isNotEmpty => words,
          _ => null,
        },
        sent: switch (json['sent']) {
          final Map<Object?, Object?> sent => (
            at: DateTime.tryParse(sent['at']?.toString() ?? ''),
            by: sent['by'] as String? ?? '',
            // A newer Host may know other states, which are not a success.
            state:
                ManagementSentState.values
                    .where((state) => state.name == sent['state'])
                    .firstOrNull ??
                ManagementSentState.unknown,
            problem: sent['problem'] as String?,
          ),
          _ => null,
        },
      );
    }
    return null;
  }

  /// Opens in the same way as the Terminal of a worker.
  ManagementAssignment get terminal => ManagementAssignment(
    id: '',
    title: title,
    state: ManagementAssignmentState.running,
    chatId: '',
    projectId: projectId,
    workspaceId: workspaceId,
    workspaceInstanceId: '',
    workspaceName: workspaceName,
    tabId: tabId,
  );
}
