/// Status of a persistent ordered todo item owned by the group chat lead.
enum ManagementLeadTodoStatus {
  pending,
  inProgress,
  completed;

  static ManagementLeadTodoStatus fromWire(Object? value) => switch (value) {
    'inProgress' => ManagementLeadTodoStatus.inProgress,
    'completed' => ManagementLeadTodoStatus.completed,
    _ => ManagementLeadTodoStatus.pending,
  };

  String get wire => name;

  String get trayStatus => switch (this) {
    ManagementLeadTodoStatus.pending => 'pending',
    ManagementLeadTodoStatus.inProgress => 'in_progress',
    ManagementLeadTodoStatus.completed => 'completed',
  };
}

/// An ordered todo item stored on the Host, separate from `live.plan`.
final class ManagementLeadTodo {
  const ManagementLeadTodo({
    required this.id,
    required this.order,
    required this.content,
    required this.status,
    this.assignmentId,
    this.assignmentTitle,
    this.assignmentState,
    this.waitForAssignmentId,
    this.waitTitle,
    this.waitState,
  });

  static ManagementLeadTodo? fromJson(Object? input) {
    if (input is! Map ||
        input['id'] is! String ||
        input['content'] is! String) {
      return null;
    }
    return ManagementLeadTodo(
      id: input['id'] as String,
      order: input['order'] is int ? input['order'] as int : 0,
      content: input['content'] as String,
      status: ManagementLeadTodoStatus.fromWire(input['status']),
      assignmentId: input['assignmentId'] as String?,
      assignmentTitle: input['assignmentTitle'] as String?,
      assignmentState: input['assignmentState'] as String?,
      waitForAssignmentId: input['waitForAssignmentId'] as String?,
      waitTitle: input['waitTitle'] as String?,
      waitState: input['waitState'] as String?,
    );
  }

  final String id;
  final int order;
  final String content;
  final ManagementLeadTodoStatus status;
  final String? assignmentId;
  final String? assignmentTitle;
  final String? assignmentState;
  final String? waitForAssignmentId;
  final String? waitTitle;
  final String? waitState;

  bool get isWaiting =>
      waitForAssignmentId != null &&
      const {'preparing', 'running', 'needsInput'}.contains(waitState);
}
