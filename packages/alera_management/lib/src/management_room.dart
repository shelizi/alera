import 'management_agent_client.dart';
import 'management_assignment.dart';

enum ManagementRoomAuthor { user, bot, worker }

enum ManagementRoomDelivery {
  queued,
  sending,
  answering,
  delivered,
  answered,
  failed,
  interrupted,
  uncertain,
  cancelled,

  /// Reported by a newer Host.
  unknown,
}

/// Who gets a message: a Bot, or the worker of an assignment.
typedef ManagementRoomTarget = ({bool bot, String id, String name});

/// One entry in the group chat of a project.
class ManagementRoomMessage {
  const ManagementRoomMessage({
    required this.sequence,
    required this.id,
    required this.projectId,
    required this.author,
    required this.authorName,
    required this.text,
    this.workspaceId,
    this.authorId,
    this.replyTo,
    this.event,
    this.assignmentId,
    this.target,
    this.delivery,
    this.problem,
    this.createdAt,
  });

  static ManagementRoomMessage? fromJson(ManagementJson json) {
    final target = json['target'];
    final author = ManagementRoomAuthor.values
        .where((author) => author.name == json['author'])
        .firstOrNull;
    if (json
        case {
          'sequence': final int sequence,
          'id': final String id,
          'projectId': final String project,
          'text': final String text,
        }
        when author != null) {
      return ManagementRoomMessage(
        sequence: sequence,
        id: id,
        projectId: project,
        author: author,
        authorName: json['authorName'] as String? ?? '',
        text: text,
        workspaceId: json['workspaceId'] as String?,
        authorId: json['authorId'] as String?,
        replyTo: json['replyTo'] as String?,
        event: json['event'] == null
            ? null
            : ManagementAssignmentState.values.firstWhere(
                (state) => state.name == json['event'],
                orElse: () => ManagementAssignmentState.unknown,
              ),
        assignmentId: json['assignmentId'] as String?,
        target: target is Map
            ? (
                bot: target['kind'] == 'bot',
                id: target['id'] as String? ?? '',
                name: target['name'] as String? ?? '',
              )
            : null,
        delivery: json['delivery'] == null
            ? null
            : ManagementRoomDelivery.values.firstWhere(
                (state) => state.name == json['delivery'],
                orElse: () => ManagementRoomDelivery.unknown,
              ),
        problem: json['problem'] as String?,
        createdAt: DateTime.tryParse(json['createdAt'] as String? ?? ''),
      );
    }
    return null;
  }

  final int sequence;
  final String id;
  final String projectId;
  final ManagementRoomAuthor author;
  final String authorName;
  final String text;
  final String? workspaceId;
  final String? authorId;
  final String? replyTo;

  /// What happened to a worker. It may be in another state by now.
  final ManagementAssignmentState? event;
  final String? assignmentId;
  final ManagementRoomTarget? target;
  final ManagementRoomDelivery? delivery;
  final String? problem;
  final DateTime? createdAt;
}

class ManagementRoom {
  const ManagementRoom({
    required this.projectId,
    required this.name,
    this.leadBotId,
    this.unread = 0,
    this.readSequence = 0,
    this.lastMessage,
  });

  factory ManagementRoom.fromJson(ManagementJson json) => ManagementRoom(
    projectId: json['projectId'] as String,
    name: json['name'] as String? ?? '',
    leadBotId: json['leadBotId'] as String?,
    unread: json['unread'] as int? ?? 0,
    readSequence: json['readSequence'] as int? ?? 0,
    lastMessage: json['lastMessage'] == null
        ? null
        : ManagementRoomMessage.fromJson(managementJson(json['lastMessage'])),
  );

  final String projectId;
  final String name;

  /// Gets the messages that name nobody.
  final String? leadBotId;
  final int unread;
  final int readSequence;
  final ManagementRoomMessage? lastMessage;
}

class ManagementRoomPage {
  const ManagementRoomPage({
    this.messages = const [],
    this.hasMore = false,
    this.workers = const [],
    this.reachable = const {},
    this.chats = const {},
  });

  factory ManagementRoomPage.fromJson(ManagementJson json) {
    final work = managementItems(json['assignments']);
    return ManagementRoomPage(
      messages: [
        for (final item in managementItems(json['messages']))
          ?ManagementRoomMessage.fromJson(item),
      ],
      hasMore: json['hasMore'] == true,
      workers: [for (final item in work) ?ManagementAssignment.fromJson(item)],
      reachable: {
        for (final item in work)
          if (item['canBeTold'] == true) item['id'] as String,
      },
      chats: {
        for (final item in managementItems(json['chats']))
          (item['projectId'] as String, item['botId'] as String):
              item['chatId'] as String,
      },
    );
  }

  /// Oldest first.
  final List<ManagementRoomMessage> messages;
  final bool hasMore;

  /// The work these messages speak of and the workers that can be written to,
  /// as they are now.
  final List<ManagementAssignment> workers;

  /// Workers that take another instruction.
  final Set<String> reachable;

  /// The chat in which a Bot answers a group, by project and Bot.
  final Map<(String, String), String> chats;
}

extension ManagementRoomRequests on ManagementAgentClient {
  Future<List<ManagementRoom>> rooms() async => [
    for (final room in managementItems((await request('rooms'))['rooms']))
      ManagementRoom.fromJson(room),
  ];

  /// Without [projectId], the messages of all groups.
  Future<ManagementRoomPage> roomMessages({
    String? projectId,
    String? workspaceId,
    int? before,
  }) async => ManagementRoomPage.fromJson(
    await request('roomMessages', {
      'projectId': ?projectId,
      'workspaceId': ?workspaceId,
      'beforeSequence': ?before,
    }),
  );

  /// The same [id] is stored once, so a failed request can be repeated.
  Future<void> postRoomMessage({
    required String id,
    required String projectId,
    required String text,
    String? workspaceId,
    String? replyTo,
    ManagementRoomTarget? target,
  }) => request('postRoomMessage', {
    'messageId': id,
    'projectId': projectId,
    'text': text,
    'workspaceId': ?workspaceId,
    'replyTo': ?replyTo,
    if (target != null)
      'target': {'kind': target.bot ? 'bot' : 'assignment', 'id': target.id},
  });

  Future<void> cancelRoomMessage(String id) =>
      request('cancelRoomMessage', {'messageId': id});
  Future<void> retryRoomMessage(String id) =>
      request('retryRoomMessage', {'messageId': id});
  Future<void> markRoomRead(String projectId, int sequence) =>
      request('markRoomRead', {'projectId': projectId, 'sequence': sequence});
  Future<void> setRoomLead(String projectId, String? botId) =>
      request('setRoomLead', {'projectId': projectId, 'botId': botId});
}
