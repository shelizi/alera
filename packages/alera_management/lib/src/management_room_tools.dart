import 'management_agent_client.dart';
import 'management_assignment.dart';
import 'management_room.dart';

/// Whether an Agent was closed, and what the user has to confirm if not.
/// [unsure] when Git could not tell what a closed one left behind.
typedef ManagementRoomClosing = ({
  bool closed,
  bool working,
  int changes,
  bool unsure,
});

/// Whose messages are looked for: of one Bot, or of the workers of one kind of
/// Agent, or of all of the kind.
typedef ManagementRoomSearchAuthor = ({
  ManagementRoomAuthor kind,
  String? id,
  String? agentType,
});

/// Requests of the group chat that exist only when the features of the room
/// name them.
extension ManagementRoomToolRequests on ManagementAgentClient {
  /// As in the status of a conversation, and empty while the Agent of the Bot
  /// does not run.
  Future<Object?> roomCommands(String botId) async =>
      (await request('roomCommands', {'botId': botId}))['commands'];

  /// The Host asks back when the Agent works. An older one also does for
  /// uncommitted changes, which are only told about now.
  Future<ManagementRoomClosing> closeRoomWorker(
    String assignmentId, {
    required bool confirmed,
  }) async {
    final json = await request('closeRoomWorker', {
      'assignmentId': assignmentId,
      'confirmed': confirmed,
    }, const Duration(seconds: 30));
    return (
      closed: json['closed'] == true,
      working: json['working'] == true,
      changes: json['changes'] as int? ?? 0,
      unsure: json.containsKey('changes') && json['changes'] == null,
    );
  }

  Future<void> reopenRoomWorker(String assignmentId) => request(
    'reopenRoomWorker',
    {'assignmentId': assignmentId},
    const Duration(seconds: 60),
  );

  /// Oldest first, like the messages themselves. At least one of the first
  /// five has to be given.
  Future<ManagementRoomPage> searchRoomMessages({
    String text = '',
    ManagementRoomSearchAuthor? author,
    String? projectId,
    DateTime? from,
    DateTime? until,
    int? before,
    bool fuzzy = false,
    int? searchSnapshot,
    int? searchOffset,
  }) async => ManagementRoomPage.fromJson(
    await request('searchRoomMessages', {
      if (text.isNotEmpty) 'text': text,
      if (author != null)
        'author': {
          'kind': author.kind.name,
          'id': ?author.id,
          'agentType': ?author.agentType,
        },
      'projectId': ?projectId,
      'from': ?from?.toUtc().toIso8601String(),
      'until': ?until?.toUtc().toIso8601String(),
      'beforeSequence': ?before,
      if (fuzzy) 'fuzzy': true,
      if (fuzzy) 'searchSnapshot': ?searchSnapshot,
      if (fuzzy) 'searchOffset': ?searchOffset,
    }),
  );

  Future<void> setRoomSearchFuzzy(bool enabled) =>
      request('setRoomSearchFuzzy', {'enabled': enabled});

  Future<void> pinRoomMessage(String messageId, {required bool pinned}) =>
      request('pinRoomMessage', {'messageId': messageId, 'pinned': pinned});

  /// Refused when [approvalId] is no longer what the Agent asks.
  Future<void> answerWorkerApproval({
    required String assignmentId,
    required String approvalId,
    required bool allow,
  }) => request('answerWorkerApproval', {
    'assignmentId': assignmentId,
    'approvalId': approvalId,
    'allow': allow,
  });

  /// All work, the newest change first.
  Future<List<ManagementAssignment>> roomBoard({String? projectId}) async => [
    for (final item in managementItems(
      (await request('roomBoard', {'projectId': ?projectId}))['assignments'],
    ))
      ?ManagementAssignment.fromJson(item),
  ];

  /// What the work behind a report did to one file.
  Future<({String patch, bool truncated})> roomChangeDiff(
    String messageId,
    String path,
  ) async {
    final json = await request('roomChangeDiff', {
      'messageId': messageId,
      'path': path,
    });
    return (
      patch: json['diff'] as String? ?? '',
      truncated: json['truncated'] == true,
    );
  }

  /// False when the Agent of the Bot was not in a turn of the group chat.
  Future<bool> stopRoomAnswer(String botId) async =>
      (await request('stopRoomAnswer', {'botId': botId}))['stopped'] == true;
}
