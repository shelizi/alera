import 'management_agent_client.dart';
import 'management_room.dart';

/// How long the provider still has a conversation in its prompt cache.
class ManagementCache {
  const ManagementCache({
    this.expiresAt,
    this.basis,
    this.tokens,
    this.keeping = false,
    this.stopped,
  });

  static ManagementCache? fromJson(Object? json) => json is! Map
      ? null
      : ManagementCache(
          expiresAt: DateTime.tryParse(json['expiresAt']?.toString() ?? ''),
          basis: switch (json['basis']) {
            'reported' => ManagementCacheBasis.reported,
            'configured' => ManagementCacheBasis.configured,
            _ => ManagementCacheBasis.estimated,
          },
          tokens: json['contextTokens'] as int?,
          keeping: json['keeping'] == true,
          stopped: json['stopped'] as String?,
        );

  /// Null when nobody knows.
  final DateTime? expiresAt;
  final ManagementCacheBasis? basis;

  /// The size of the conversation.
  final int? tokens;

  /// Whether the Host asks before it ends.
  final bool keeping;

  /// Why the Host does not: `missed`, `idleUser`, `noOpenWork` or `off`.
  final String? stopped;
}

/// Where the end of a cache comes from.
enum ManagementCacheBasis { reported, estimated, configured }

/// When the Host asks an Agent how things stand, so its cache stays alive.
class ManagementKeepWarm {
  const ManagementKeepWarm({
    required this.enabled,
    required this.idleHours,
    required this.silentMinutes,
    required this.checksToday,
    required this.agents,
  });

  static ManagementKeepWarm? fromJson(Object? json) => json is! Map
      ? null
      : ManagementKeepWarm(
          enabled: json['enabled'] == true,
          idleHours: json['idleHours'] as int? ?? 5,
          silentMinutes: json['silentMinutes'] as int? ?? 20,
          checksToday: json['checksToday'] as int? ?? 0,
          agents: [
            for (final agent in managementItems(json['agents'] ?? const []))
              if (agent['agentType'] case final String type)
                (
                  type: type,
                  name: agent['name'] as String? ?? type,
                  enabled: agent['enabled'] == true,
                  minutes: agent['minutes'] as int?,
                  defaultMinutes: agent['defaultMinutes'] as int?,
                  known: agent['known'] == true,
                ),
          ],
        );
  final bool enabled;

  /// Without a message of the user for so long, nothing is kept alive.
  final int idleHours;

  /// Silent work of a Bot is looked at after so long.
  final int silentMinutes;
  final int checksToday;
  final List<ManagementKeepWarmAgent> agents;
}

/// One kind of Agent. [known] says whether the time its cache lives was found
/// out. [minutes] is null until somebody entered any.
typedef ManagementKeepWarmAgent = ({
  String type,
  String name,
  bool enabled,
  int? minutes,
  int? defaultMinutes,
  bool known,
});

extension ManagementCacheRequests on ManagementAgentClient {
  /// What is null stays as it is.
  Future<void> setKeepWarm({
    bool? enabled,
    int? idleHours,
    int? silentMinutes,
  }) => request('setRoomKeepWarm', {
    'enabled': ?enabled,
    'idleHours': ?idleHours,
    'silentMinutes': ?silentMinutes,
  });

  Future<void> setAgentKeepWarm(String type, {required bool enabled}) =>
      request('setRoomKeepWarm', {
        'agents': {
          type: {'enabled': enabled},
        },
      });

  /// Null brings back the default.
  Future<void> setAgentKeepWarmMinutes(String type, int? minutes) =>
      request('setRoomKeepWarm', {
        'agents': {
          type: {'minutes': minutes},
        },
      });

  /// How often a Bot may be told about its Agents in one day.
  Future<void> setBotWakesADay(int limit) =>
      request('setBotWakesADay', {'limit': limit});

  /// Whether and how long finished reports wait before the lead is woken.
  Future<void> setLeadReportDelay({
    bool? combineReports,
    int? mergeMinutes,
    int? reportCount,
    bool? todoNow,
  }) => request('setLeadReportDelay', {
    'combineReports': ?combineReports,
    'mergeMinutes': ?mergeMinutes,
    'reportCount': ?reportCount,
    'todoNow': ?todoNow,
  });

  /// Hands a waiting report to the lead without waiting longer.
  Future<void> handLeadReportNow(String id) =>
      request('handLeadReportNow', {'assignmentId': id});

  /// How long a report waits for the lead before it is reminded.
  Future<void> setRoomReminder(int minutes) =>
      request('setRoomReminder', {'minutes': minutes});

  /// How many Agents a Bot may have at work at once. Null is no limit.
  Future<void> setBotWorkerLimit(int? limit) =>
      request('setBotWorkerLimit', {'limit': limit});

  /// Whether dispatched Agents reply with an outline or the full format.
  Future<void> setBotReportFormat(String format) =>
      request('setBotReportFormat', {'format': format});

  /// Whether quota-paused Agents resume automatically after quota recovers.
  Future<void> setBotQuotaAutoResume({required bool enabled}) =>
      request('setBotQuotaAutoResume', {'enabled': enabled});

  /// Quota handover policy (`off`, `askLead`, `auto`) and wait threshold.
  Future<void> setBotQuotaHandover({String? mode, int? afterMinutes}) =>
      request('setBotQuotaHandover', {
        if (mode != null) 'mode': mode,
        if (afterMinutes != null) 'afterMinutes': afterMinutes,
      });

  /// Per-drive disk space reminder thresholds in GB.
  Future<void> setBotDiskSpaceThresholds(Map<String, int> thresholds) =>
      request('setBotDiskSpaceThresholds', {'thresholds': thresholds});

  Future<void> setLeadOrder(List<ManagementDispatchOrderEntry> order) =>
      request('setBotDispatchOrder', {
        'leadOrder': [for (final entry in order) entry.toJson()],
      });

  /// Ordered fallback list and mode (`auto` or `manual`) for workers proposed
  /// without profileId.
  Future<void> setBotDispatchOrder(
    List<ManagementDispatchOrderEntry>? order, {
    bool? restrictDispatch,
    String? mode,
  }) => request('setBotDispatchOrder', {
    if (order != null) 'order': [for (final entry in order) entry.toJson()],
    if (restrictDispatch != null) 'restrictDispatch': restrictDispatch,
    if (mode != null) 'mode': mode,
  });
}
