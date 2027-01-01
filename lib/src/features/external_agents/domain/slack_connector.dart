/// The Slack connector of `connector.list`. The token and the webhook are only
/// ever written, so there is nothing here that could hold them.
library;

const List<String> slackNoticeKinds = <String>[
  'claimed',
  'question',
  'reported',
  'accepted',
];

Map<String, Object?> _map(Object? value) =>
    value is Map ? Map<String, Object?>.from(value) : const <String, Object?>{};

String _text(Object? value) => value is String ? value : '';

class const SlackConnector({
  final String id = '',
  final String name = 'Slack',
  final bool enabled = false,

  /// Kept as the Host sent it.
  final List<Object?> projects = const <Object?>[],
  final String channelId = '',
  final String channelLabel = '',
  final String dotMemberId = '',
  final bool useSubagents = true,
  final Set<String> notices = const <String>{},
  final bool hasUserToken = false,
  final bool hasWebhook = false,
  final String? problem,
}) {
  factory SlackConnector.fromJson(Map<String, Object?> json) {
    final config = _map(json['config']);
    final notify = _map(config['notify']);
    return SlackConnector(
      id: _text(json['id'] ?? json['connectorId']),
      name: _text(json['name']),
      enabled: json['enabled'] == true,
      projects: switch (json['projects']) {
        final List<Object?> projects => projects,
        _ => const <Object?>[],
      },
      channelId: _text(config['channelId']),
      channelLabel: _text(config['channelLabel']),
      dotMemberId: _text(config['dotMemberId']),
      useSubagents: config['useSubagents'] != false,
      notices: <String>{
        for (final kind in slackNoticeKinds)
          if (notify[kind] == true) kind,
      },
      hasUserToken: json['hasUserToken'] == true,
      hasWebhook: json['hasWebhook'] == true,
      problem: json['problem'] as String?,
    );
  }

  /// The first Slack connector of a list, or one that is not saved yet.
  static SlackConnector fromList(Object? value) {
    final map = _map(value);
    final items = value is List ? value : map['connectors'] ?? map['items'];
    if (items is List) {
      for (final item in items) {
        if (item is Map && item['kind'] == 'slack') {
          return SlackConnector.fromJson(_map(item));
        }
      }
    }
    return const SlackConnector();
  }

  bool get saved => id.isNotEmpty;

  SlackConnector copyWith({
    bool? enabled,
    String? channelId,
    String? channelLabel,
    String? dotMemberId,
    bool? useSubagents,
    Set<String>? notices,
  }) => SlackConnector(
    id: id,
    name: name,
    enabled: enabled ?? this.enabled,
    projects: projects,
    channelId: channelId ?? this.channelId,
    channelLabel: channelLabel ?? this.channelLabel,
    dotMemberId: dotMemberId ?? this.dotMemberId,
    useSubagents: useSubagents ?? this.useSubagents,
    notices: notices ?? this.notices,
    hasUserToken: hasUserToken,
    hasWebhook: hasWebhook,
    problem: problem,
  );

  Map<String, Object?> toSetPayload() => <String, Object?>{
    if (saved) 'id': id,
    'kind': 'slack',
    'name': name.isEmpty ? 'Slack' : name,
    'enabled': enabled,
    'projects': projects,
    'config': <String, Object?>{
      'channelId': channelId,
      'channelLabel': channelLabel,
      'dotMemberId': dotMemberId,
      'useSubagents': useSubagents,
      'notify': <String, Object?>{
        for (final kind in slackNoticeKinds) kind: notices.contains(kind),
      },
    },
  };
}
