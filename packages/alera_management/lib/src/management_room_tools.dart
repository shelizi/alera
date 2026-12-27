import 'management_agent_client.dart';

/// Requests of the group chat that exist only when the features of the room
/// name them.
extension ManagementRoomToolRequests on ManagementAgentClient {
  /// As in the status of a conversation, and empty while the Agent of the Bot
  /// does not run.
  Future<Object?> roomCommands(String botId) async =>
      (await request('roomCommands', {'botId': botId}))['commands'];
}
