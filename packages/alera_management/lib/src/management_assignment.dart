import 'management_agent_renewal.dart';
import 'management_cache.dart';
import 'management_external_work.dart';
import 'management_remote_work.dart';
import 'management_session_cache.dart';

enum ManagementAssignmentState {
  preparing,
  running,
  needsInput,
  reported,
  accepted,
  failed,
  stopped,
  lost,
  uncertain,

  /// Reported by a newer Host.
  unknown;

  bool get active => switch (this) {
    preparing || running || needsInput || uncertain => true,
    _ => false,
  };
}

/// How far the check of a report is by the Bot that is responsible for it, or
/// by the lead.
enum ManagementLeadCheck {
  /// Nobody checks it right now, so the user can ask for it.
  open,

  /// The Bot will hear of it in a moment.
  asked,

  /// The Bot works on that now.
  checking,
}

typedef ManagementWorkerApproval = ({String id, String title, String detail});

/// What an Agent does right now, as its own status says.
enum ManagementWorkerActivity {
  working,

  /// Shows an approval or a question.
  waiting,
  done,

  /// It does not say, or the Host is older.
  unknown,
}

/// The evidence of work the user ends, which tells it from what was accepted
/// before the button had this name.
const managementMarkedDone = 'Marked as done by the user in Alera.';

/// Quota or rate-limit pause metadata attached to an assignment or room Agent.
class ManagementQuotaPause {
  const ManagementQuotaPause({
    required this.kind,
    this.reason = '',
    this.resetsAt,
    this.menuOpen = false,
  });

  static ManagementQuotaPause? fromJson(Object? raw) {
    if (raw is! Map) return null;
    final resets = raw['resetsAt'];
    return ManagementQuotaPause(
      kind: raw['kind']?.toString() ?? 'quotaExhausted',
      reason: raw['reason']?.toString() ?? '',
      resetsAt: resets is String ? DateTime.tryParse(resets) : null,
      menuOpen: raw['menuOpen'] == true,
    );
  }

  final String kind;
  final String reason;
  final DateTime? resetsAt;
  final bool menuOpen;

  /// Local `HH:MM` estimate when the Host knows the reset time.
  String? get estimatedTimeText {
    final at = resetsAt?.toLocal();
    if (at == null) return null;
    final hh = at.hour.toString().padLeft(2, '0');
    final mm = at.minute.toString().padLeft(2, '0');
    return '$hh:$mm';
  }
}

/// Handover link from a quota-paused assignment to its replacement worker.
class ManagementCurrentUsage {
  const ManagementCurrentUsage({
    required this.status,
    this.weekPercent,
    this.tokens,
  });

  static ManagementCurrentUsage? fromJson(Object? raw) {
    if (raw is! Map) return null;
    final map = Map<String, Object?>.from(raw);
    final status = map['status'];
    if (status is! String || status.isEmpty) return null;
    final week = map['weekPercent'];
    final tokens = map['tokens'];
    return ManagementCurrentUsage(
      status: status,
      weekPercent: week is num ? week.toDouble() : null,
      tokens: tokens is int ? tokens : null,
    );
  }

  final String status;
  final double? weekPercent;
  final int? tokens;
}

class ManagementQuotaHandover {
  const ManagementQuotaHandover({
    required this.assignmentId,
    required this.profileName,
    this.agentType = '',
    this.state = 'done',
  });

  static ManagementQuotaHandover? fromJson(Object? raw) {
    if (raw is! Map) return null;
    final id = raw['assignmentId']?.toString() ?? '';
    if (id.isEmpty) return null;
    return ManagementQuotaHandover(
      assignmentId: id,
      profileName: raw['profileName']?.toString() ?? '',
      agentType: raw['agentType']?.toString() ?? '',
      state: raw['state']?.toString() ?? 'done',
    );
  }

  final String assignmentId;
  final String profileName;
  final String agentType;
  final String state;
}

/// Work a Bot handed to an Agent in a Terminal, or the lead to another Bot.
class ManagementAssignment {
  const ManagementAssignment({
    required this.id,
    required this.title,
    required this.state,
    required this.chatId,
    required this.projectId,
    required this.workspaceId,
    required this.workspaceInstanceId,
    this.workspaceName = '',
    this.profileName = '',
    this.agentType = '',
    this.tabId,
    this.report,
    this.reportTruncated = false,
    this.botId = '',
    this.workerBotId,
    this.acceptedByUser = false,
    this.acceptedByBot = false,
    this.acceptedEvidence,
    this.error,
    this.createdAt,
    this.endedAt,
    this.activity = ManagementWorkerActivity.unknown,
    this.activeSince,
    this.reportsActivity = true,
    this.updatedAt,
    this.reportedAt,
    this.reportMessageId,
    this.canClose = false,
    this.canReopen = false,
    this.continues,
    this.followed = false,
    this.approval,
    this.cache,
    this.renewal,
    this.leadCheck,
    this.leadCheckProblem,
    this.mergeUntil,
    this.remote,
    this.from,
    this.peerControl,
    this.external,
    this.quotaPause,
    this.handedOverTo,
    this.handedOverFrom,
    this.currentUsage,
    this.stateName = '',
  });

  static ManagementAssignment? fromJson(ManagementJson json) {
    String text(String key) => switch (json[key]) {
      final String value => value,
      _ => '',
    };
    DateTime? time(String key) => DateTime.tryParse(text(key));
    if (text('id').isEmpty) return null;
    final remote = ManagementRemoteWork.fromJson(json['remote']);
    final activity = json['activity'];
    return ManagementAssignment(
      id: text('id'),
      title: remote == null ? text('title') : remote.title,
      state: ManagementAssignmentState.values.firstWhere(
        (state) => state.name == json['state'],
        orElse: () => ManagementAssignmentState.unknown,
      ),
      chatId: text('chatId'),
      projectId: text('projectId'),
      workspaceId: text('workspaceId'),
      workspaceInstanceId: text('workspaceInstanceId'),
      workspaceName: text('workspaceName'),
      profileName: text('profileName'),
      agentType: text('agentType'),
      tabId: json['tabId'] as String?,
      report: json['report'] as String?,
      reportTruncated: json['reportTruncated'] == true,
      botId: text('botId'),
      workerBotId: json['workerBotId'] as String?,
      acceptedByUser: json['acceptedBy'] == 'user',
      acceptedByBot: json['acceptedBy'] == 'bot',
      acceptedEvidence: json['acceptedEvidence'] as String?,
      error: json['lastError'] as String?,
      createdAt: time('createdAt'),
      endedAt: time('endedAt'),
      activity: switch (activity is Map ? activity['state'] : null) {
        'working' => ManagementWorkerActivity.working,
        'waiting' || 'blocked' => ManagementWorkerActivity.waiting,
        'done' => ManagementWorkerActivity.done,
        _ => ManagementWorkerActivity.unknown,
      },
      activeSince: activity is Map
          ? DateTime.tryParse(activity['since']?.toString() ?? '')
          : null,
      // The state of its work says enough about a Bot.
      reportsActivity:
          activity != null ||
          json['workerBotId'] != null ||
          !json.containsKey('activity'),
      updatedAt: time('updatedAt'),
      reportedAt: time('reportedAt'),
      reportMessageId: json['reportMessageId'] as String?,
      canClose: json['canClose'] == true,
      canReopen: json['canReopen'] == true,
      continues: json['continues'] as String?,
      followed: json['followed'] == true,
      approval: switch (json['approval']) {
        {
          'id': final String id,
          'title': final String title,
          'detail': final String detail,
        } =>
          (id: id, title: title, detail: detail),
        _ => null,
      },
      cache: ManagementCache.fromJson(json['cache']),
      renewal: ManagementAgentRenewal.fromJson(json['renewal']),
      leadCheck: ManagementLeadCheck.values
          .where((check) => check.name == json['leadCheck'])
          .firstOrNull,
      leadCheckProblem: json['leadCheckProblem'] as String?,
      mergeUntil: time('mergeUntil'),
      remote: remote,
      from: json['from'] as String?,
      peerControl: ManagementPeerControl.fromJson(json['peerControl']),
      external: ManagementExternalWork.fromJson(json['external']),
      quotaPause: ManagementQuotaPause.fromJson(json['quotaPause']),
      handedOverTo: ManagementQuotaHandover.fromJson(json['handedOverTo']),
      handedOverFrom: json['handedOverFrom'] as String?,
      currentUsage: ManagementCurrentUsage.fromJson(json['currentUsage']),
      stateName: text('state'),
    );
  }

  /// When something about it changed last.
  final DateTime? updatedAt;
  final DateTime? reportedAt;

  /// The accepted work this is new progress of.
  final String? continues;

  /// Whether the Agent was added to the chat, not started from it.
  final bool followed;

  /// The message of the group chat with its last report.
  final String? reportMessageId;

  /// Whether its Agent can be ended with its tab, or opened again.
  final bool canClose;
  final bool canReopen;

  /// What it asks to be allowed. Null as well when the Host cannot answer
  /// exactly this request.
  final ManagementWorkerApproval? approval;
  final ManagementCache? cache;
  final ManagementAgentRenewal? renewal;

  /// Null when it is no report, when there is no lead, and from an older Host.
  /// Then the user marks work of the user as done.
  final ManagementLeadCheck? leadCheck;

  /// Why the Bot does not hear of it now.
  final String? leadCheckProblem;

  /// Its report waits for others. The lead gets it by then at the latest.
  final DateTime? mergeUntil;

  /// Null for the work of this computer.
  final ManagementRemoteWork? remote;

  /// The computer that asked this one for the work.
  final String? from;

  /// Null for work of this computer, and from an older Host.
  final ManagementPeerControl? peerControl;

  /// Null for work of an Agent in a Terminal, and from an older Host.
  final ManagementExternalWork? external;

  /// Set while the Agent is paused for quota or rate limit and waiting to resume.
  final ManagementQuotaPause? quotaPause;

  /// Set when this quota-paused work was handed over to a replacement Agent.
  final ManagementQuotaHandover? handedOverTo;

  /// The earlier assignment ID if this work took over after a quota pause.
  final String? handedOverFrom;

  /// Cumulative measured usage so far for an active assignment.
  final ManagementCurrentUsage? currentUsage;

  final String id;
  final String title;
  final ManagementAssignmentState state;

  /// As the Host sent it, for a state this app does not know.
  final String stateName;
  final String chatId;
  final String projectId;
  final String workspaceId;
  final String workspaceInstanceId;
  final String workspaceName;
  final String profileName;
  final String agentType;
  final String? tabId;

  /// The last words of the worker, which are not proof of anything.
  final String? report;
  final bool reportTruncated;
  final bool acceptedByUser;
  final bool acceptedByBot;

  /// The Bot that is responsible for it, and checks the result.
  final String botId;

  /// The Bot that does it in its own chat, without a Terminal. Null for the
  /// work of an Agent.
  final String? workerBotId;

  /// Whether the user started or added it without a Bot, so nobody else ends
  /// it.
  bool get ofUser => botId == 'user';

  /// A report that waits for the user to press a button. Nothing can be decided here about work on another computer.
  bool get waitsForUser =>
      remote == null &&
      state == ManagementAssignmentState.reported &&
      (leadCheck == ManagementLeadCheck.open || leadCheck == null && ofUser);

  /// What was checked.
  final String? acceptedEvidence;
  final String? error;
  final DateTime? createdAt;
  final DateTime? endedAt;
  final ManagementWorkerActivity activity;
  final DateTime? activeSince;

  /// False when the Host knows no status of this Agent.
  final bool reportsActivity;
}

/// The workers of one Bot and what holds it back.
class ManagementBotWork {
  const ManagementBotWork({
    required this.botId,
    this.assignments = const [],
    this.paused = false,
    this.pausedByUser = false,
    this.waitingReasons = const {},
  });

  factory ManagementBotWork.fromJson(ManagementJson json) {
    final reason = managementJson(json['dispatch'] ?? const {})['pausedReason'];
    return ManagementBotWork(
      botId: json['botId'] as String,
      assignments: [
        for (final item in managementItems(json['assignments']))
          ?ManagementAssignment.fromJson(item),
      ],
      paused: reason is String,
      pausedByUser: reason == 'user',
      waitingReasons: {
        for (final item in managementItems(json['waitingNotices']))
          if (item case {
            'assignmentId': final String id,
            'blockedReason': final String reason,
          })
            id: reason,
      },
    );
  }

  final String botId;

  /// Newest first.
  final List<ManagementAssignment> assignments;
  final bool paused;
  final bool pausedByUser;

  /// Why the Bot was not told about an assignment yet, by its ID.
  final Map<String, String> waitingReasons;

  int get running => assignments.where((item) => item.state.active).length;
}
