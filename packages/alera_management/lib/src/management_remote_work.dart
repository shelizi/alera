import 'management_agent_client.dart';
import 'management_room.dart';

/// Progress metadata for a file transferred between two Hosts.
class ManagementRemoteFile {
  const ManagementRemoteFile({
    required this.fileId,
    required this.name,
    required this.size,
    this.sentBytes = 0,
    this.state = 'pending',
    this.problem,
    this.messageId = '',
  });

  static ManagementRemoteFile? fromJson(Object? json) => switch (json) {
    {'fileId': final String fileId, 'name': final String name} =>
      ManagementRemoteFile(
        fileId: fileId,
        name: name,
        size: (json['size'] as num?)?.toInt() ?? 0,
        sentBytes:
            (json['sentBytes'] as num?)?.toInt() ??
            (json['receivedBytes'] as num?)?.toInt() ??
            0,
        state: json['state'] as String? ?? 'pending',
        problem: json['problem'] as String?,
        messageId: json['messageId'] as String? ?? '',
      ),
    _ => null,
  };

  final String fileId;
  final String name;
  final int size;
  final int sentBytes;
  final String state;
  final String? problem;

  /// The message it goes with. Empty from an older Host.
  final String messageId;

  bool get done => state == 'sent' || state == 'ready';
  bool get active =>
      state == 'pending' || state == 'sending' || state == 'receiving';
  double get progress => size <= 0 ? 0 : (sentBytes / size).clamp(0.0, 1.0);
}

/// Incoming file-wait state attached to a peer message on B before start.
class ManagementRemoteIncomingFiles {
  const ManagementRemoteIncomingFiles({
    required this.state,
    this.files = const [],
  });

  static ManagementRemoteIncomingFiles? fromJson(Object? json) =>
      switch (json) {
        {'state': final String state} => ManagementRemoteIncomingFiles(
          state: state,
          files: [
            for (final item in managementItems(json['files']))
              if (ManagementRemoteFile.fromJson(item) case final file?) file,
          ],
        ),
        _ => null,
      };

  final String state;
  final List<ManagementRemoteFile> files;
}

/// Where work runs that was sent to another computer. That computer owns it,
/// so this is only what it last told.
class ManagementRemoteWork {
  const ManagementRemoteWork({
    required this.runtimeId,
    required this.hostName,
    this.projectName = '',
    this.title = '',
    this.contact,
    this.stopping = false,
    this.stopProblem,
    this.model,
    this.effort,
    this.modelNote,
    this.arrived = true,
    this.checking = false,
    this.canCheck = false,
    this.files = const [],
    this.owner,
    this.takenOver = false,
    this.leadBotId,
    this.acceptedBy,
    this.canAccept = false,
    this.canTakeBack = false,
  });

  static ManagementRemoteWork? fromJson(Object? json) => switch (json) {
    {'runtimeId': final String runtime, 'hostName': final String host} =>
      ManagementRemoteWork(
        runtimeId: runtime,
        hostName: host,
        projectName: json['projectName'] as String? ?? '',
        title: json['title'] as String? ?? '',
        contact: json['contact'] as String?,
        stopping: json['stopping'] == true,
        stopProblem: json['stopProblem'] as String?,
        model: json['model'] as String?,
        effort: json['effort'] as String?,
        modelNote: json['modelNote'] as String?,
        arrived: json['arrived'] != false,
        checking: json['checking'] == true,
        canCheck: json['canCheck'] == true,
        owner: ManagementPeerOwner.of(json['owner']),
        takenOver: json['takenOver'] == true,
        leadBotId: json['leadBotId'] as String?,
        acceptedBy: ManagementPeerOwner.of(json['acceptedBy']),
        canAccept: json['canAccept'] == true,
        canTakeBack: json['canTakeBack'] == true,
        files: [
          for (final item in managementItems(json['files']))
            if (ManagementRemoteFile.fromJson(item) case final file?) file,
        ],
      ),
    _ => null,
  };

  final String runtimeId;
  final String hostName;
  final String projectName;

  /// Without the name of the computer, which older apps read in front of it.
  final String title;

  /// Why nobody knows how it stands now, or null while that is known.
  final String? contact;

  /// A stop is on its way there.
  final bool stopping;
  final String? stopProblem;

  /// What the work was started with. Null for what is set on that computer.
  final String? model;
  final String? effort;

  /// Why nobody can say that it runs with [model].
  final String? modelNote;

  /// Whether the other computer ever confirmed it.
  final bool arrived;

  /// It is being asked because the user wants to know.
  final bool checking;

  /// Whether asking it now can help.
  final bool canCheck;
  final List<ManagementRemoteFile> files;

  /// Who is in charge. Null for work that takes no further orders, and from an
  /// older Host.
  final ManagementPeerOwner? owner;

  /// Someone on the other computer is in charge.
  final bool takenOver;

  /// Set when a lead gave the work out.
  final String? leadBotId;
  final ManagementPeerOwner? acceptedBy;
  final bool canAccept;
  final bool canTakeBack;

  bool get hasPendingFiles => files.any((file) => file.active);
}

/// Who is in charge of work one computer does for another. "Remote" is the
/// computer that gave the work out, "host" the one that does it.
enum ManagementPeerOwner {
  remoteLead,
  remoteUser,
  hostUser,
  hostLead;

  static ManagementPeerOwner? of(Object? name) =>
      values.where((owner) => owner.name == name).firstOrNull;
}

/// Who is in charge of work another computer asked this one for.
class ManagementPeerControl {
  const ManagementPeerControl({
    required this.owner,
    this.acceptedBy,
    this.canTakeOver = false,
    this.canHandBack = false,
  });

  static ManagementPeerControl? fromJson(Object? json) {
    if (json is! Map) return null;
    final owner = ManagementPeerOwner.of(json['owner']);
    if (owner == null) return null;
    return ManagementPeerControl(
      owner: owner,
      acceptedBy: ManagementPeerOwner.of(json['acceptedBy']),
      canTakeOver: json['canTakeOver'] == true,
      canHandBack: json['canHandBack'] == true,
    );
  }

  final ManagementPeerOwner owner;
  final ManagementPeerOwner? acceptedBy;
  final bool canTakeOver;
  final bool canHandBack;
}

/// Another computer of the account that work can be sent to.
typedef ManagementRoomPeer = ({String runtimeId, String name});

/// A project of another computer that the group chat has work of.
typedef ManagementRemoteRoom = ({
  String projectId,
  String runtimeId,
  String hostName,
  String name,
});

typedef ManagementRemoteWorktree = ({String id, String name});
typedef ManagementRemoteProfile = ({String id, String name, String agentType});
typedef ManagementRemoteProject = ({
  String id,
  String name,
  List<ManagementRemoteWorktree> worktrees,
});

/// What another computer lets this one do, as it said last.
class ManagementRemoteHost {
  const ManagementRemoteHost({
    required this.runtimeId,
    required this.name,
    this.looking = false,
    this.problem,
    this.supportsAttachments = false,
    this.supportsModelChoice = false,
    this.projects = const [],
    this.moreProjects = false,
    this.profiles = const [],
  });

  factory ManagementRemoteHost.fromJson(ManagementJson json) =>
      ManagementRemoteHost(
        runtimeId: json['runtimeId'] as String,
        name: json['name'] as String? ?? '',
        looking: json['state'] == 'looking' || json['state'] == 'unknown',
        problem: json['problem'] as String?,
        supportsAttachments: json['supportsAttachments'] == true,
        supportsModelChoice: json['supportsModelChoice'] == true,
        moreProjects: json['moreProjects'] == true,
        projects: [
          for (final item in managementItems(json['projects']))
            if (item['id'] case final String id)
              (
                id: id,
                name: item['name'] as String? ?? '',
                worktrees: [
                  for (final tree in managementItems(item['worktrees']))
                    if (tree['id'] case final String id)
                      (id: id, name: tree['name'] as String? ?? ''),
                ],
              ),
        ],
        profiles: [
          for (final item in managementItems(json['profiles']))
            if (item['id'] case final String id)
              (
                id: id,
                name: item['name'] as String? ?? '',
                agentType: item['agentType'] as String? ?? '',
              ),
        ],
      );

  final String runtimeId;
  final String name;

  /// Whether its answer is still awaited, so the lists may be old.
  final bool looking;

  /// Why nothing can be sent there now, as a sentence of the Host.
  final String? problem;
  final bool supportsAttachments;

  /// Whether a model and a thinking level can be chosen for work there.
  final bool supportsModelChoice;
  final List<ManagementRemoteProject> projects;

  /// It allows more projects than its list carries.
  final bool moreProjects;
  final List<ManagementRemoteProfile> profiles;

  /// What the group chat calls a project of this computer.
  String room(String project) => 'peer:$runtimeId:$project';
}

/// Which Agent starts on another computer, and where.
typedef ManagementRemoteStart = ({
  String runtimeId,
  String projectId,
  String workspaceId,
  String profileId,
});

extension ManagementRemoteRequests on ManagementAgentClient {
  /// Answers at once with what is known. With [refresh] the other computers
  /// are asked as well, and the group chat changes once they have answered.
  Future<List<ManagementRemoteHost>> remoteProjects({
    required bool refresh,
  }) async {
    final json = await request('remoteProjects', {'refresh': refresh});
    return [
      for (final host in managementItems(json['hosts']))
        ManagementRemoteHost.fromJson(host),
    ];
  }

  /// Asks the other computer now how the work with this ID stands. It never
  /// sends the work again, and the group chat changes with the answer.
  Future<void> checkRemoteWork(String id) =>
      request('checkRemoteWork', {'assignmentId': id});

  /// Takes charge of work again that someone on the other computer took over.
  Future<void> takeBackRemoteWork(String id) =>
      request('takeBackRemoteWork', {'assignmentId': id});

  /// On the computer that does the work: the user here takes charge of it.
  Future<void> takeOverPeerWork(String id) =>
      request('takeOverPeerWork', {'assignmentId': id});

  /// Gives charge back to whoever gave the work out.
  Future<void> handBackPeerWork(String id) =>
      request('handBackPeerWork', {'assignmentId': id});

  /// Lets the lead of this computer check work of another one.
  Future<void> askLeadForPeerWork(String id) =>
      request('askLeadForPeerWork', {'assignmentId': id});

  /// Asks the computer that would do the work what the Agent offers there,
  /// which can take seconds. It says why when it cannot tell.
  Future<ManagementAgentModels> remoteAgentModels({
    required String runtimeId,
    required String profileId,
  }) async => managementAgentModels(
    await request('remoteAgentModels', {
      'runtimeId': runtimeId,
      'profileId': profileId,
    }, const Duration(seconds: 90)),
  );

  /// Sends [text] to another computer as the task of a new Agent. The same
  /// [id] starts it once. The answer says only that it is on its way.
  Future<ManagementRoomMessage?> startRemoteRoomWorker({
    required String id,
    required ManagementRemoteStart start,
    required String text,
    ManagementWorkerChoice choice = (model: null, effort: null),
    List<ManagementAttachment> attachments = const [],
  }) async {
    final json = await request('startRemoteRoomWorker', {
      'messageId': id,
      'runtimeId': start.runtimeId,
      'projectId': start.projectId,
      'workspaceId': start.workspaceId,
      'profileId': start.profileId,
      'text': text,
      'model': ?choice.model,
      'effort': ?choice.effort,
      if (attachments.isNotEmpty)
        'attachments': [for (final item in attachments) item.toRequest()],
    });
    return json['message'] is Map
        ? ManagementRoomMessage.fromJson(managementJson(json['message']))
        : null;
  }
}
