/// When the lead goes on in a new conversation. Only a newer Host sends it.
class ManagementFreshChat {
  const ManagementFreshChat({
    required this.mode,
    required this.compactions,
    required this.growthPercent,
    required this.fillPercent,
    this.count = 0,
    this.dueKind,
    this.dueValue = 0,
    this.approved = false,
    this.waitsFor = const [],
    this.blockedNow = const [],
  });

  /// `off`, `remind` or `auto`.
  final String mode;
  final int compactions;
  final int growthPercent;
  final int fillPercent;

  /// Compactions of the conversation so far.
  final int count;

  /// `compactions` or `growth` while a new conversation is due.
  final String? dueKind;
  final int dueValue;

  /// The user agreed, and the Host waits for a suitable moment.
  final bool approved;

  /// What the Host still waits for before it does it by itself.
  final List<String> waitsFor;

  /// What even the button has to wait for.
  final List<String> blockedNow;

  static ManagementFreshChat? fromJson(Object? json) {
    if (json is! Map) return null;
    final due = json['due'];
    List<String> words(Object? list) => [
      if (list is List) ...list.whereType<String>(),
    ];
    int number(Object? value) => value is num ? value.toInt() : 0;
    return ManagementFreshChat(
      mode: json['mode'] as String? ?? 'remind',
      compactions: number(json['compactions']),
      growthPercent: number(json['growthPercent']),
      fillPercent: number(json['fillPercent']),
      count: number(json['count']),
      dueKind: due is Map ? due['kind'] as String? : null,
      dueValue: due is Map ? number(due['value']) : 0,
      approved: json['approved'] == true,
      waitsFor: words(json['waitsFor']),
      blockedNow: words(json['blockedNow']),
    );
  }
}
