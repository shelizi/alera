import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_reachability.dart';

const mobileManagementCapability = 'mobileManagementAgentV1';
const mobileBotsCapability = 'mobileManagementBotsV1';
const mobileRoomsCapability = 'mobileManagementRoomsV1';
const mobileManagementAttentionCapability = 'mobileManagementAttentionV1';
const mobileManagementAccessEventsCapability = 'mobileManagementAccessEventsV1';

/// The Host takes the requests of a phone that concern another computer.
const mobileRemoteDispatchCapability = 'mobileRemoteDispatchV1';
const mobileRemoteDispatchRequests = {
  'remoteProjects',
  'remoteAgentModels',
  'startRemoteRoomWorker',
  'takeOverPeerWork',
  'handBackPeerWork',
  'askLeadForPeerWork',
};

/// What work on another computer changed and named.
const mobileRemoteResultsCapability = 'mobileRemoteResultsV1';
const mobileRemoteResultRequests = {
  'remoteResults',
  'remoteResultDiff',
  'fetchRemoteResult',
  'readRemoteResult',
};

/// The Host draws the Mermaid blocks of a chat.
const mobileDiagramsCapability = 'chatDiagramsV1';

/// The access answer with what the connected Host can do, for the pages.
ManagementJson mobileManagementAccessAt(
  ManagementJson access,
  Set<String> capabilities,
) => {
  ...access,
  'remoteDispatch': capabilities.contains(mobileRemoteDispatchCapability),
  'remoteResults': capabilities.contains(mobileRemoteResultsCapability),
  'diagrams': capabilities.contains(mobileDiagramsCapability),
};

/// Sent by a Host with [mobileManagementAccessEventsCapability] when access may
/// be different from its last answer.
const mobileManagementAccessChanged = 'managementAccessChanged';

/// How long to wait before access is verified again. A Host that tells of
/// changes is only asked in case one was missed, but as often as any other
/// until it [answered].
Duration mobileManagementCheckInterval(
  Set<String> capabilities, {
  required bool answered,
}) => Duration(
  seconds:
      answered && capabilities.contains(mobileManagementAccessEventsCapability)
      ? 45
      : 3,
);

/// What pages may ask for, by the access it needs. The Host decides the same
/// again; a method missing here fails before it leaves the phone.
const mobileManagementReads = {
  'sessions',
  'sessionStatus',
  'sessionHistory',
  'actionReceipts',
  'events',
  'bots',
  'rooms',
  'roomMessages',
  'roomNotices',
  'roomRelations',
  'roomBoard',
  'roomAgents',
  'roomCommands',
  'roomChangeDiff',
  'roomReview',
  'searchRoomMessages',
  'leadTodos',
  'toolDetail',
  'attachmentContent',
  'renderDiagram',
};
const mobileManagementReviews = {'permission', 'actionDecision'};
const mobileManagementControls = {
  'createSession',
  'updateSession',
  'startSession',
  'prompt',
  'cancel',
  'stop',
  'flushHistory',
  'setConfigOption',
  'saveBots',
  'createBotSession',
  'saveBotSchedule',
  'deleteBotSchedule',
  'runBotSchedule',
  'saveLeadTodo',
  'deleteLeadTodo',
  'switchAgent',
  'uploadAttachment',
  'rewindSession',
  'forkBotSession',
  'postRoomMessage',
  'cancelRoomMessage',
  'retryRoomMessage',
  'answerRoomQuestion',
  'resolveBotCreationQuestion',
  'sendQuestionToAgent',
  'dismissRoomQuestion',
  'pinRoomMessage',
  'stopRoomAnswer',
  'startRoomWorker',
  'followRoomAgent',
  'unfollowRoomAgent',
  'sendRoomMessageNow',
  'markRoomRead',
  'recallRoomMessage',
  'setRoomLiveReplies',
  'setRoomUndo',
  'setRoomSearchFuzzy',
  'setBotWakesADay',
  'setRoomReminder',
  'setBotWorkerLimit',
  'setLeadReportDelay',
  'handLeadReportNow',
  'setBotDispatchOrder',
  'setBotQuotaAutoResume',
  'setBotQuotaHandover',
  'setBotDiskSpaceThresholds',
  'setBotReportFormat',
  'setRoomKeepWarm',
  'setRoomLead',
  'ensureRoomLead',
  'acceptAssignment',
  'askLeadToCheck',
  'stopAssignment',
  'takeBackRemoteWork',
  'remoteProjects',
  'remoteAgentModels',
  'startRemoteRoomWorker',
  'takeOverPeerWork',
  'handBackPeerWork',
  'askLeadForPeerWork',
  'remoteResults',
  'remoteResultDiff',
  'fetchRemoteResult',
  'readRemoteResult',
  'saveRoomLead',
  // It can start the Agent, so reading is not enough.
  'roomAgentModels',
  'roomLeadOptions',
  'setRoomLeadOption',
};

const mobileManagementDisabledMessage =
    'Enable paired mobile management access in the desktop Management Agent settings.';

/// Shown while the Host does not answer. What is on screen stays.
const mobileManagementSlowMessage =
    'The computer is slow to answer. Trying again...';

/// Whether an unanswered access check only means a slow path, so that what was
/// allowed stays usable until the next one. The Host decides every request
/// anew, so this opens nothing it would refuse.
bool mobileManagementOnlySlow(
  Object error, {

  /// Whether this connection was allowed and still works.
  required bool authorized,

  /// Whether the Host said that access changed since its last answer.
  required bool changed,

  /// Checks in a row that already went unanswered.
  required int misses,
  required DateTime askedAt,
  required DateTime? Function() lastReceivedAt,
}) =>
    error is TimeoutException &&
    authorized &&
    !changed &&
    misses == 0 &&
    (lastReceivedAt()?.isAfter(askedAt) ?? false);

/// The Host's answer about access, refused when it contradicts itself.
ManagementJson verifiedMobileManagementAccess(Object? reply) {
  final access = managementJson(reply);
  final mode = access['mode'];
  if (!['disabled', 'readOnly', 'control', 'review'].contains(mode) ||
      access['enabled'] != (mode != 'disabled') ||
      access['canControl'] != (mode == 'control' || mode == 'review') ||
      access['canReview'] != (mode == 'review')) {
    throw const FormatException('Invalid management access policy');
  }
  return access;
}

bool mobileManagementAllows(ManagementJson? access, String method) {
  if (access == null || access['enabled'] != true) return false;
  if (mobileManagementReads.contains(method)) return true;
  if (mobileManagementReviews.contains(method)) {
    return access['canReview'] == true;
  }
  if (mobileRemoteDispatchRequests.contains(method) &&
      access['remoteDispatch'] != true) {
    return false;
  }
  if (mobileRemoteResultRequests.contains(method) &&
      access['remoteResults'] != true) {
    return false;
  }
  return access['canControl'] == true &&
      mobileManagementControls.contains(method);
}

/// Whether [error] only means that the Host could not be asked, which says
/// nothing about access.
bool mobileManagementUnanswered(Object error) =>
    isHostReachabilityFailure(normalizeHostConnectionError(error)) ||
    _unanswered.any(error.toString().contains);

const _unanswered = [
  // The Host has too much to do, and says so before it looks at the device.
  'The runtime host is busy.',
  // The Host could not read what it has to decide by.
  'Management preferences unavailable.',
  'Paired device unavailable.',
  // The question never left this device, or its connection was closed.
  'Too many pending runtime requests.',
  'Mobile runtime client closed.',
  'Mobile runtime client is disposed.',
  'The relay transport is not connected.',
];

/// What a failed request is told as: without an answer of the Host, or with
/// [error] as it is. A timeout keeps its type, which is looked for by itself.
Object mobileManagementFailure(Object error) =>
    error is! TimeoutException &&
        error is! ManagementUnanswered &&
        mobileManagementUnanswered(error)
    ? ManagementUnanswered(error is StateError ? error.message : '$error')
    : error;

/// The Host lists the Agents it can start. An older one lists all it supports
/// and refuses the others when they are used.
class MobileBotsClient extends ManagementAgentClient {
  const MobileBotsClient(super.rpc, this._access) : super.mobile();
  final ManagementJson? Function() _access;

  @override
  Future<List<ManagementJson>> providers() async => [
    for (final id in _access()?['providers'] as List? ?? const [])
      {'provider': id, 'available': true},
  ];

  @override
  Future<ManagementJson> preferences() async => {
    'preferences': {'defaultProvider': _access()?['defaultProvider']},
  };
}
