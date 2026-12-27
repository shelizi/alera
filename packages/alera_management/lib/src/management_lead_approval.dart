import 'management_agent_client.dart';
import 'management_session_cache.dart';

/// Something the lead of the group chat asks to be allowed. Its Agent takes the
/// answer through its own chat, whichever chat shows the request.
class ManagementLeadApproval {
  const ManagementLeadApproval({
    required this.id,
    required this.title,
    required this.scope,
    required this.turnId,
    required this.permission,
  });

  /// Null for a request that could not be shown whole or answered exactly.
  static ManagementLeadApproval? fromJson(Object? json) {
    if (json case {
      'id': final String id,
      'title': final String title,
      'managementSessionId': final String session,
      'generation': final String generation,
      'turnId': final String turnId,
      'permission': {'params': Map(), 'review': Map()},
    }) {
      try {
        return ManagementLeadApproval(
          id: id,
          title: title,
          scope: ManagementScope(session, generation),
          turnId: turnId,
          permission: managementJson(json['permission']),
        );
      } on Object {
        return null;
      }
    }
    return null;
  }

  final String id;
  final String title;
  final ManagementScope scope;
  final String turnId;

  /// As the chat of the lead gets it.
  final ManagementJson permission;

  /// An Agent may use an [id] again after it started anew.
  String get key => '${scope.sessionId}/${scope.generation}/$turnId/$id';
}
