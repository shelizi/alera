import 'package:alera_management/alera_management.dart';
import 'package:alera_mobile/src/features/runtime/domain/host_reachability.dart';

const mobileManagementCapability = 'mobileManagementAgentV1';
const mobileBotsCapability = 'mobileManagementBotsV1';
const mobileRoomsCapability = 'mobileManagementRoomsV1';
const mobileManagementAttentionCapability = 'mobileManagementAttentionV1';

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
  'roomRelations',
  'roomBoard',
  'roomAgents',
  'roomCommands',
  'roomChangeDiff',
  'roomReview',
  'searchRoomMessages',
  'toolDetail',
  'attachmentContent',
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
  'switchAgent',
  'uploadAttachment',
  'rewindSession',
  'forkBotSession',
  'postRoomMessage',
  'cancelRoomMessage',
  'retryRoomMessage',
  'answerRoomQuestion',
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
  'setBotWakesADay',
  'setRoomReminder',
  'setRoomKeepWarm',
  'setRoomLead',
  'ensureRoomLead',
  'acceptAssignment',
  'stopAssignment',
  'saveRoomLead',
  // It can start the Agent, so reading is not enough.
  'roomAgentModels',
  'roomLeadOptions',
  'setRoomLeadOption',
};

const mobileManagementDisabledMessage =
    'Enable paired mobile management access in the desktop Management Agent settings.';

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
  return access['canControl'] == true &&
      mobileManagementControls.contains(method);
}

/// Whether [error] only means that the Host could not be asked, which says
/// nothing about access.
bool mobileManagementUnanswered(Object error) =>
    isHostReachabilityFailure(normalizeHostConnectionError(error)) ||
    // The Host has too much to do, and says so before it looks at the device.
    error.toString().contains('The runtime host is busy.');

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
