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

  /// The projects it wakes and reports for. None means it serves no project.
  final List<String> projects = const <String>[],
  final String channelId = '',
  final String channelLabel = '',
  final String dotMemberId = '',
  final bool useSubagents = true,
  final Set<String> notices = const <String>{
    'claimed',
    'question',
    'reported',
    'accepted',
  },
  final bool hasUserToken = false,
  final bool hasWebhook = false,

  /// The code for why Alera turned it off.
  final String? problem,

  /// The code for why only the notices stopped.
  final String? notifyProblem,
}) {
  factory SlackConnector.fromJson(Map<String, Object?> json) {
    final config = _map(json['config']);
    final notify = _map(config['notify']);
    return SlackConnector(
      id: _text(json['id'] ?? json['connectorId']),
      name: _text(json['name']),
      enabled: json['enabled'] == true,
      projects: <String>[
        if (json['projects'] case final List<Object?> projects)
          for (final project in projects)
            if (project is String) project,
      ],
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
      notifyProblem: json['notifyProblem'] as String?,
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
    List<String>? projects,
  }) => SlackConnector(
    id: id,
    name: name,
    enabled: enabled ?? this.enabled,
    projects: projects ?? this.projects,
    channelId: channelId ?? this.channelId,
    channelLabel: channelLabel ?? this.channelLabel,
    dotMemberId: dotMemberId ?? this.dotMemberId,
    useSubagents: useSubagents ?? this.useSubagents,
    notices: notices ?? this.notices,
    hasUserToken: hasUserToken,
    hasWebhook: hasWebhook,
    problem: problem,
    notifyProblem: notifyProblem,
  );

  Map<String, Object?> toSetPayload() => <String, Object?>{
    if (saved) 'connectorId': id,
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
