import 'package:alera/src/features/external_agents/domain/external_access.dart';
import 'package:alera/src/features/external_agents/domain/slack_connector.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';

/// The `external.*` and `connector.*` requests. Only a local client may send
/// them.
class RuntimeExternalAgentsRepository(final RuntimeHostClient _client) {
  /// Checking a repository for keys can take a while.
  static const Duration _slow = Duration(seconds: 60);

  Stream<void> get changes => _client.runtimeEvents.where(
    (event) =>
        event.name == 'externalAccessChanged' ||
        // The page shows whether the relay reaches this computer.
        event.name == 'mobileRelayChanged' ||
        event.name == aleraRuntimeHostConnectedEvent,
  );

  Future<ExternalAccess> access() async => ExternalAccess.fromJson(
    await _client.runtimeRequest(
      'external.access',
      const <String, Object?>{},
      _slow,
    ),
  );

  Future<void> setAccess({
    required int expectedRevision,
    required bool enabled,
    required List<ExternalSharedProject> projects,
    required List<String> denyGlobs,
  }) => _client.runtimeRequest('external.setAccess', <String, Object?>{
    'expectedRevision': expectedRevision,
    'enabled': enabled,
    'projects': <Map<String, Object?>>[
      for (final project in projects)
        <String, Object?>{
          'projectId': project.projectId,
          'allowWrite': project.allowWrite,
          'allowCommands': project.allowCommands,
        },
    ],
    'denyGlobs': denyGlobs,
  }, _slow);

  /// Exactly one of [agentId] and [displayName].
  Future<void> confirmGrant({
    required String grantId,
    required bool canWrite,
    String? agentId,
    String? displayName,
  }) => _client.runtimeRequest('external.confirmGrant', <String, Object?>{
    'grantId': grantId,
    'access': canWrite ? 'write' : 'read',
    'agentId': ?agentId,
    'displayName': ?displayName,
  }, _slow);

  Future<void> revokeGrant(String grantId) => _client.runtimeRequest(
    'external.revokeGrant',
    <String, Object?>{'grantId': grantId},
    _slow,
  );

  Future<void> revokeAgent(String agentId) => _client.runtimeRequest(
    'external.revokeAgent',
    <String, Object?>{'agentId': agentId},
    _slow,
  );

  Future<void> updateAgent(
    String agentId, {
    bool? canWrite,
    bool? allowCommands,
    int? maxConcurrent,
  }) => _client.runtimeRequest('external.updateAgent', <String, Object?>{
    'agentId': agentId,
    if (canWrite != null) 'access': canWrite ? 'write' : 'read',
    'maxConcurrent': ?maxConcurrent,
    'allowCommands': ?allowCommands,
  }, _slow);

  Future<List<ExternalAuditRecord>> audit({
    int? before,
    required int limit,
  }) async => ExternalAuditRecord.listFromJson(
    await _client.runtimeRequest('external.audit', <String, Object?>{
      'before': ?before,
      'limit': limit,
    }),
  );

  Future<SlackConnector> slack() async =>
      SlackConnector.fromList(await _client.runtimeRequest('connector.list'));

  Future<SlackConnector> saveSlack(SlackConnector connector) async =>
      SlackConnector.fromList(
        await _client.runtimeRequest('connector.set', connector.toSetPayload()),
      );

  /// [secret] is `userToken` or `webhook`. The value is never read back.
  Future<void> setSecret(String connectorId, String secret, String value) =>
      _client.runtimeRequest('connector.setSecret', <String, Object?>{
        'connectorId': connectorId,
        'secret': secret,
        'value': value,
      });

  Stream<void> get connectorChanges =>
      _client.runtimeEvents.where((event) => event.name == 'connectorsChanged');

  /// Null when Slack took the test message, or the code for why not.
  Future<String?> testSlack(String connectorId) async {
    final reply = await _client.runtimeRequest(
      'connector.test',
      <String, Object?>{'connectorId': connectorId},
      _slow,
    );
    if (reply is Map && reply['ok'] == true) return null;
    return reply is Map && reply['problem'] is String
        ? reply['problem'] as String
        : 'uncertain';
  }
}
