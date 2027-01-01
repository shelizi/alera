import 'management_session_cache.dart';

/// How the Host's call to wake an external Agent went.
typedef ManagementExternalWake = ({String state, String? problem});

/// Work an external Agent does. It has no Terminal: the Agent claims it and
/// reports by itself. Every field may be missing.
class ManagementExternalWork {
  const ManagementExternalWork({
    this.number,
    this.agentName = '',
    this.claimed = false,
    this.leaseExpiresAt,
    this.lastContactAt,
    this.unreadMessages = 0,
    this.wake,
    this.riskPaths = const [],
    this.riskPathsPending = false,
  });

  static ManagementExternalWork? fromJson(Object? value) {
    if (value is! Map) return null;
    final json = ManagementJson.from(value);
    DateTime? time(String key) => switch (json[key]) {
      final String value => DateTime.tryParse(value),
      _ => null,
    };
    return ManagementExternalWork(
      number: switch (json['number']) {
        final num number => number.toInt(),
        _ => null,
      },
      agentName: switch (json['agentName']) {
        final String name => name,
        _ => '',
      },
      claimed: json['claimed'] == true,
      leaseExpiresAt: time('leaseExpiresAt'),
      lastContactAt: time('lastContactAt'),
      unreadMessages: switch (json['unreadMessages']) {
        final num count => count.toInt(),
        _ => 0,
      },
      wake: switch (json['wake']) {
        {'state': final String state, 'problem': final String? problem} => (
          state: state,
          problem: problem,
        ),
        {'state': final String state} => (state: state, problem: null),
        _ => null,
      },
      riskPathsPending: json['riskPathsPending'] == true,
      riskPaths: [
        if (json['riskPaths'] case final List<Object?> paths)
          for (final path in paths)
            if (path is String) path,
      ],
    );
  }

  /// Shown as #1234.
  final int? number;
  final String agentName;
  final bool claimed;

  /// The work is taken back if nothing is heard until then.
  final DateTime? leaseExpiresAt;
  final DateTime? lastContactAt;

  /// Messages the Agent has not read.
  final int unreadMessages;
  final ManagementExternalWake? wake;

  /// Changed files that run when the project is built.
  final List<String> riskPaths;

  /// The changes are still being read, so an empty list says nothing yet.
  final bool riskPathsPending;
}
