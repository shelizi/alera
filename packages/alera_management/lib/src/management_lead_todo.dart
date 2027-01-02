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
    required this.title,
    required this.details,
    required this.content,
    required this.status,
    this.assignmentId,
    this.assignmentTitle,
    this.assignmentState,
    this.keepOpenOnAcceptance,
    this.waitForAssignmentId,
    this.waitTitle,
    this.waitState,
    this.standing,
    this.updatedAt,
  });

  static ManagementLeadTodo? fromJson(Object? input) {
    if (input is! Map ||
        input['id'] is! String ||
        (input['title'] is! String &&
            input['details'] is! String &&
            input['content'] is! String)) {
      return null;
    }
    final content = switch (input['content']) {
      final String value => value,
      _ => input['details'] is String ? input['details'] as String : '',
    };
    final details = switch (input['details']) {
      final String value => value,
      _ => content,
    };
    final rawTitle = input['title'];
    return ManagementLeadTodo(
      id: input['id'] as String,
      order: input['order'] is int ? input['order'] as int : 0,
      title: rawTitle is String && rawTitle.trim().isNotEmpty
          ? rawTitle
          : _legacyTitle(content),
      details: details,
      content: content,
      status: ManagementLeadTodoStatus.fromWire(input['status']),
      assignmentId: input['assignmentId'] as String?,
      assignmentTitle: input['assignmentTitle'] as String?,
      assignmentState: input['assignmentState'] as String?,
      keepOpenOnAcceptance: input['keepOpenOnAcceptance'] is bool
          ? input['keepOpenOnAcceptance'] as bool
          : null,
      waitForAssignmentId: input['waitForAssignmentId'] as String?,
      waitTitle: input['waitTitle'] as String?,
      waitState: input['waitState'] as String?,
      standing: input['standing'] as String?,
      updatedAt: switch (input['updatedAt']) {
        final String value => DateTime.tryParse(value),
        _ => null,
      },
    );
  }

  final String id;
  final int order;
  final String title;
  final String details;

  /// Kept for callers reading the Host's legacy `content` field.
  final String content;
  final ManagementLeadTodoStatus status;
  final String? assignmentId;
  final String? assignmentTitle;
  final String? assignmentState;
  final bool? keepOpenOnAcceptance;
  final String? waitForAssignmentId;
  final String? waitTitle;
  final String? waitState;

  /// `ready`, `waitingWork`, `waitingUser`, `inProgress` or `completed`, as the
  /// Host tells it. Null from an older Host.
  final String? standing;
  final DateTime? updatedAt;

  bool get isWaiting =>
      waitForAssignmentId != null &&
      const {'preparing', 'running', 'needsInput'}.contains(waitState);

  static String _legacyTitle(String content) {
    final firstLine = content.trim().split(RegExp(r'\r\n|\n|\r')).first.trim();
    return String.fromCharCodes(firstLine.runes.take(80));
  }
}
