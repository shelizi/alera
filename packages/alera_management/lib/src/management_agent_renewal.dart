/// When an Agent of the lead goes on in a new conversation. Only a newer Host
/// sends any of this.
class const ManagementAgentRenewalSettings({
  /// `off`, `remind` or `auto`.
  final String mode = 'auto',
  final int contentTokens = 0,
  final int compactions = 0,
  final int jobs = 0,
  final int hours = 0,
}) {
  static ManagementAgentRenewalSettings? fromJson(Object? json) {
    if (json is! Map || json['mode'] is! String) return null;
    int number(String key) => switch (json[key]) {
      final int value => value,
      _ => 0,
    };
    return ManagementAgentRenewalSettings(
      mode: json['mode'] as String,
      contentTokens: number('contentTokens'),
      compactions: number('compactions'),
      jobs: number('jobs'),
      hours: number('hours'),
    );
  }
}

/// What the Host says about the conversation of one worker.
class const ManagementAgentRenewal({
  /// `usable`, `expiring`, `due` or `afterDone`.
  final String state = 'usable',

  /// `expired`, `compactions`, `jobs` or `age`.
  final String? reason,

  /// Why it went on in a new conversation the last time.
  final String? renewedReason,
}) {
  static ManagementAgentRenewal? fromJson(Object? json) {
    if (json is! Map || json['state'] is! String) return null;
    return ManagementAgentRenewal(
      state: json['state'] as String,
      reason: json['reason'] as String?,
      renewedReason: json['renewedReason'] as String?,
    );
  }
}
