import 'management_bot.dart';
import 'management_session_cache.dart';

export 'management_session_cache.dart';

typedef ManagementRpc = Future<Object?> Function(
  String type,
  ManagementJson payload,
  Duration timeout,
);

/// Thin, explicitly addressed RPC adapter. It never infers a management
/// target from a selected project, tab, other device or cached generation.
class ManagementAgentClient {
  const ManagementAgentClient(this._rpc) : _prefix = 'managementAgent';
  const ManagementAgentClient.mobile(this._rpc) : _prefix = 'mobile.management';
  final String _prefix;
  final ManagementRpc _rpc;

  Future<ManagementJson> request(
    String method, [
    ManagementJson payload = const {},
    Duration timeout = const Duration(seconds: 15),
  ]) async => managementJson(await _rpc('$_prefix.$method', payload, timeout));

  Future<ManagementJson> mobileAccess() => request('access');
  Future<ManagementJson> attention() => request('attention');

  Future<ManagementJson> preferences() => request('preferences');
  Future<List<ManagementJson>> providers() async =>
      managementItems((await request('providers'))['items']);
  Future<ManagementJson> providerSnapshot() => request('providers');
  Future<ManagementJson> probeProvider(String provider, int revision) =>
      request('probeProvider', {
        'provider': provider,
        'expectedRevision': revision,
      });

  Future<ManagementJson> savePreferences(
    int revision,
    ManagementJson preferences,
  ) => request('setPreferences', {
    'expectedRevision': revision,
    'preferences': preferences,
  });

  Future<List<ManagementJson>> sessions({bool includeArchived = false}) async =>
      managementItems(
        (await request('sessions', {
          'includeArchived': includeArchived,
        }))['items'],
      );

  Future<ManagementJson> createSession({
    required String id,
    required String provider,
    required String title,
    required bool mcpEnabled,
  }) => request('createSession', {
    'managementSessionId': id,
    'provider': provider,
    'title': title,
    'mcpEnabled': mcpEnabled,
  });

  Future<ManagementJson> updateSession({
    required String id,
    required int revision,
    required String title,
    required bool pinned,
    required bool archived,
  }) => request('updateSession', {
    'managementSessionId': id,
    'expectedRevision': revision,
    'title': title,
    'pinned': pinned,
    'archived': archived,
  });

  /// The Host owns Bots, so every app and phone sees the same list.
  Future<ManagementBots> bots() async =>
      ManagementBots.fromJson(await request('bots'));

  Future<ManagementBots> saveBots(
    int revision,
    List<ManagementBot> bots,
  ) async => ManagementBots.fromJson(
    await request('saveBots', {
      'expectedRevision': revision,
      'bots': [for (final bot in bots) bot.toJson()],
    }),
  );

  /// Creates a chat reserved for the Bot, with its instructions in place.
  Future<ManagementJson> createBotSession({
    required String id,
    required String botId,
    String? provider,
    String? title,
  }) => request('createBotSession', {
    'botId': botId,
    'managementSessionId': id,
    if (provider != null) 'provider': provider,
    if (title != null) 'title': title,
  });

  Future<ManagementBots> saveBotSchedule(
    ManagementBotSchedule schedule, {
    bool? enabled,
  }) async => ManagementBots.fromJson(
    await request('saveBotSchedule', schedule.toRequest(enabled: enabled)),
  );
  Future<ManagementBots> deleteBotSchedule(String id) async =>
      ManagementBots.fromJson(await request('deleteBotSchedule', {'id': id}));
  Future<ManagementBots> runBotSchedule(String id) async =>
      ManagementBots.fromJson(await request('runBotSchedule', {'id': id}));

  /// The next Agent starts fresh and reads the conversation so far.
  Future<ManagementJson> switchAgent({
    required String id,
    required int revision,
    required String provider,
  }) => request('switchAgent', {
    'managementSessionId': id,
    'expectedRevision': revision,
    'provider': provider,
  }, const Duration(seconds: 30));

  Future<ManagementJson> status(String id) =>
      request('sessionStatus', {'managementSessionId': id});
  Future<ManagementJson> start(String id) =>
      request('startSession', {'managementSessionId': id});
  Future<ManagementJson> flushHistory(String id) =>
      request('flushHistory', {'managementSessionId': id});

  Future<ManagementJson> actionReceipts(
    String id, {
    String? beforeActionId,
    String? actionId,
    int limit = 16,
  }) {
    if (beforeActionId != null && actionId != null) {
      throw ArgumentError('Choose one receipt archive direction');
    }
    return request('actionReceipts', {
      'managementSessionId': id,
      'limit': limit,
      if (beforeActionId != null) 'beforeActionId': beforeActionId,
      if (actionId != null) 'actionId': actionId,
    });
  }

  Future<ManagementJson> history(
    String id, {
    int? after,
    int? before,
    int limit = 64,
  }) {
    if (after != null && before != null) {
      throw ArgumentError('Choose one history direction');
    }
    return request('sessionHistory', {
      'managementSessionId': id,
      'limit': limit,
      if (after != null) 'afterSequence': after,
      if (before != null) 'beforeSequence': before,
    });
  }

  Future<ManagementJson> stop(ManagementScope scope) =>
      request('stop', scope.fields);
  Future<ManagementJson> events(ManagementScope scope, int after) =>
      request('events', {...scope.fields, 'afterCursor': after, 'limit': 64});
  Future<ManagementJson> prompt(ManagementScope scope, String text) =>
      request('prompt', {...scope.fields, 'text': text});
  Future<ManagementJson> setConfigOption(
    ManagementScope scope,
    String configId,
    String value,
  ) => request('setConfigOption', {
    ...scope.fields,
    'configId': configId,
    'value': value,
  });
  Future<ManagementJson> cancel(ManagementScope scope, String turn) =>
      request('cancel', {...scope.fields, 'turnId': turn});
  Future<ManagementJson> permission(
    ManagementScope scope,
    String turn,
    String key,
    String? option,
  ) => request('permission', {
    ...scope.fields,
    'turnId': turn,
    'permissionKey': key,
    'optionId': option,
  });
  Future<ManagementJson> decide(
    ManagementScope scope,
    String turn,
    String action,
    bool approved,
  ) => request('actionDecision', {
    ...scope.fields,
    'turnId': turn,
    'actionId': action,
    'approved': approved,
  }, const Duration(seconds: 180));
}
