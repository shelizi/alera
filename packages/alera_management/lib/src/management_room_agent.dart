import 'management_agent_client.dart';
import 'management_assignment.dart';

/// Whether the group chat hears of an Agent.
enum ManagementRoomAgentLink {
  none,

  /// The user or a Bot added it, and the user can take it out again.
  followed,

  /// It works on something that was given to it in the chat.
  work,
}

/// An Agent that is open somewhere, whoever started it.
class ManagementRoomAgent {
  const ManagementRoomAgent({
    required this.tabId,
    required this.workspaceId,
    this.workspaceName = '',
    this.projectId = '',
    this.projectName = '',
    this.title = '',
    this.agentType = '',
    this.agentName = '',
    this.state = ManagementWorkerActivity.unknown,
    this.closed = false,
    this.resumed = false,
    this.problem,
    this.link = ManagementRoomAgentLink.none,
    this.assignmentId,
    this.botName,
    this.quotaPause,
  });

  static ManagementRoomAgent? fromJson(ManagementJson json) {
    String text(String key) => switch (json[key]) {
      final String value => value,
      _ => '',
    };
    if (text('tabId').isEmpty || text('workspaceId').isEmpty) return null;
    return ManagementRoomAgent(
      tabId: text('tabId'),
      workspaceId: text('workspaceId'),
      workspaceName: text('workspaceName'),
      projectId: text('projectId'),
      projectName: text('projectName'),
      title: text('title'),
      agentType: text('agentType'),
      agentName: text('agentName'),
      state: switch (json['state']) {
        'working' => ManagementWorkerActivity.working,
        'waiting' || 'blocked' => ManagementWorkerActivity.waiting,
        'done' => ManagementWorkerActivity.done,
        _ => ManagementWorkerActivity.unknown,
      },
      closed: json['state'] == 'closed',
      resumed: json['resumed'] == true,
      problem: json['problem'] as String?,
      link: ManagementRoomAgentLink.values.firstWhere(
        (link) => link.name == json['link'],
        orElse: () => ManagementRoomAgentLink.none,
      ),
      assignmentId: json['assignmentId'] as String?,
      botName: json['botName'] as String?,
      quotaPause: ManagementQuotaPause.fromJson(json['quotaPause']),
    );
  }

  final String tabId;
  final String workspaceId;
  final String workspaceName;
  final String projectId;
  final String projectName;

  /// The title of its tab.
  final String title;
  final String agentType;
  final String agentName;
  final ManagementWorkerActivity state;

  /// Its tab is closed. It is still added, and reports once it is resumed.
  final bool closed;

  /// It went on with an earlier conversation.
  final bool resumed;

  /// Why it cannot be added: `noStatus` or `hooksOff`.
  final String? problem;
  final ManagementRoomAgentLink link;
  final String? assignmentId;

  /// The Bot that is told. Null when only the user is.
  final String? botName;

  /// Set while the Agent is paused for quota or rate limit and waiting to resume.
  final ManagementQuotaPause? quotaPause;

  bool get inChat => link != ManagementRoomAgentLink.none;
  bool get followed => link == ManagementRoomAgentLink.followed;
  bool get canJoin => !inChat && problem == null && !closed;

  /// It went on without the work it had before, which the user should know.
  bool get lost => resumed && !inChat;

  String get name => title.isEmpty ? agentName : title;
  String get place =>
      [projectName, workspaceName].where((part) => part.isNotEmpty).join(' / ');
}

/// Only while the features of the room name `followAgents`.
extension ManagementRoomAgentRequests on ManagementAgentClient {
  List<ManagementRoomAgent> _agents(ManagementJson json) => [
    for (final item in managementItems(json['agents']))
      ?ManagementRoomAgent.fromJson(item),
  ];

  Future<List<ManagementRoomAgent>> roomAgents() async =>
      _agents(await request('roomAgents', const {}));

  /// Adding it twice changes nothing.
  Future<List<ManagementRoomAgent>> followRoomAgent({
    required String workspaceId,
    required String tabId,
  }) async => _agents(
    await request('followRoomAgent', {
      'workspaceId': workspaceId,
      'tabId': tabId,
    }),
  );

  Future<List<ManagementRoomAgent>> unfollowRoomAgent(
    String assignmentId,
  ) async => _agents(
    await request('unfollowRoomAgent', {'assignmentId': assignmentId}),
  );
}
