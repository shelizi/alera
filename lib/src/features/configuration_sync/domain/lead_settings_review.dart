/// What the Host compared: the lead and group chat settings of this computer
/// and the version on the server. The Host decides; an app shows and asks.
library;

typedef LeadSettingsJson = Map<String, Object?>;

LeadSettingsJson _map(Object? value) =>
    value is Map ? value.cast<String, Object?>() : const {};

List<LeadSettingsJson> _maps(Object? value) => [
  if (value is List)
    for (final item in value)
      if (item is Map) item.cast<String, Object?>(),
];

enum LeadSettingsSide { local, shared }

enum LeadSettingsChange { notShared, here, elsewhere, both }

enum LeadAgentReadiness { ready, agentMissing, modelMissing }

/// An Agent as the Host names it. No model is the default of the Agent.
final class const LeadSettingsAgent({
  required final String provider,
  final String? model,
  final String? effort,
  final LeadAgentReadiness readiness = LeadAgentReadiness.ready,
}) {
  static LeadSettingsAgent? fromJson(Object? value) {
    final json = _map(value);
    return switch (json['provider']) {
      final String provider => LeadSettingsAgent(
        provider: provider,
        model: json['model'] as String?,
        effort: json['effort'] as String?,
        readiness:
            LeadAgentReadiness.values.asNameMap()[json['readiness']] ??
            LeadAgentReadiness.ready,
      ),
      _ => null,
    };
  }
}

/// One setting that differs.
final class const LeadSettingsDifference({
  required final String id,
  required final Object? local,
  required final Object? shared,
  required final LeadSettingsChange change,
  final LeadSettingsSide? suggested,

  /// Taking the shared value changes what the lead may do.
  final bool confirm = false,
  final LeadSettingsAgent? localAgent,
  final LeadSettingsAgent? sharedAgent,
}) {
  factory fromJson(LeadSettingsJson json) => LeadSettingsDifference(
    id: json['id']! as String,
    local: json['local'],
    shared: json['shared'],
    change:
        LeadSettingsChange.values.asNameMap()[json['change']] ??
        LeadSettingsChange.both,
    suggested: LeadSettingsSide.values.asNameMap()[json['suggested']],
    confirm: json['confirm'] == true,
    localAgent: LeadSettingsAgent.fromJson(json['localAgent']),
    sharedAgent: LeadSettingsAgent.fromJson(json['sharedAgent']),
  );
}

enum LeadTextFindingKind { secret, urlPassword, path }

/// Something in the instructions that may not belong on a server.
final class const LeadTextFinding({
  required final LeadTextFindingKind kind,
  required final int line,
  required final String excerpt,
}) {
  factory fromJson(LeadSettingsJson json) => LeadTextFinding(
    kind:
        LeadTextFindingKind.values.asNameMap()[json['kind']] ??
        LeadTextFindingKind.secret,
    line: json['line'] as int? ?? 1,
    excerpt: json['excerpt'] as String? ?? '',
  );
}

/// The instructions as they would be uploaded.
final class const LeadPurposeReview({
  required final String text,

  /// False for a text that was only a note on this computer so far.
  required final bool sharedBefore,
  required final bool suggestsUpload,
  final List<LeadTextFinding> findings = const [],
});

final class const LeadSettingsReview({
  /// False when the server is too old. Everything else is empty then.
  final bool supported = true,
  final String stamp = '',
  final int? headRevision,
  final int? revision,
  final String? deviceName,
  final bool pending = false,
  final bool hasLead = true,
  final List<LeadSettingsDifference> items = const [],
  final LeadPurposeReview? purpose,
  final LeadSettingsAgent? agentInUse,
}) {
  factory fromJson(Object? value) {
    final json = _map(value);
    if (json['supported'] != true) {
      return const LeadSettingsReview(supported: false);
    }
    final purpose = _map(json['purpose']);
    return LeadSettingsReview(
      stamp: json['reviewStamp']! as String,
      headRevision: json['headRevision'] as int?,
      revision: json['revision'] as int?,
      deviceName: json['deviceName'] as String?,
      pending: json['pending'] == true,
      hasLead: json['hasLead'] == true,
      items: [
        for (final item in _maps(json['items']))
          LeadSettingsDifference.fromJson(item),
      ],
      purpose: purpose.isEmpty
          ? null
          : LeadPurposeReview(
              text: purpose['text'] as String? ?? '',
              sharedBefore: purpose['shared'] == true,
              suggestsUpload: purpose['share'] == true,
              findings: [
                for (final item in _maps(purpose['findings']))
                  LeadTextFinding.fromJson(item),
              ],
            ),
      agentInUse: LeadSettingsAgent.fromJson(_map(json['agent'])['inUse']),
    );
  }
}

typedef LeadSettingsVersion = ({int revision, String device});

enum LeadSettingsOutcome {
  uploaded,
  appliedOnly,

  /// The server did not answer. The same upload can be sent again.
  waiting,

  /// Another computer was faster, so this one has to be reviewed again.
  outdated,
}

final class const LeadSettingsSyncState({
  required final LeadSettingsReview review,
  final Map<String, LeadSettingsSide> choices = const {},
  final Set<String> confirmed = const {},

  /// The instructions as they are being edited, and as the Host checked them.
  final String? draft,
  final String? checkedDraft,
  final bool sharePurpose = false,
  final List<LeadSettingsVersion> history = const [],
  final bool busy = false,
  final String? error,
  final LeadSettingsOutcome? outcome,
}) {
  /// Starts with what the Host suggests.
  factory of(LeadSettingsReview review, {String? draft}) =>
      LeadSettingsSyncState(
        review: review,
        choices: {for (final item in review.items) item.id: ?item.suggested},
        draft: draft,
        checkedDraft: draft,
        sharePurpose: review.purpose?.suggestsUpload ?? false,
      );

  LeadSettingsSyncState copyWith({
    Map<String, LeadSettingsSide>? choices,
    Set<String>? confirmed,
    String? draft,
    bool? sharePurpose,
    List<LeadSettingsVersion>? history,
    bool busy = false,
    String? error,
    LeadSettingsOutcome? outcome,
  }) => LeadSettingsSyncState(
    review: review,
    choices: choices ?? this.choices,
    confirmed: confirmed ?? this.confirmed,
    draft: draft ?? this.draft,
    checkedDraft: checkedDraft,
    sharePurpose: sharePurpose ?? this.sharePurpose,
    history: history ?? this.history,
    busy: busy,
    error: error,
    outcome: outcome,
  );

  String get purposeText => draft ?? review.purpose?.text ?? '';

  /// An edited text has to be checked before it can leave this computer.
  bool get needsCheck =>
      draft != null &&
      draft!.trim() != (checkedDraft ?? review.purpose?.text)?.trim();

  bool takesShared(LeadSettingsDifference item) =>
      choices[item.id] == LeadSettingsSide.shared;

  bool needsConfirmation(LeadSettingsDifference item) =>
      item.confirm && takesShared(item);

  bool get canApply =>
      !busy &&
      !needsCheck &&
      review.supported &&
      review.items.every(
        (item) =>
            choices.containsKey(item.id) &&
            (!needsConfirmation(item) || confirmed.contains(item.id)),
      );
}

/// What the Host said, without the name of the exception around it.
String leadSettingsProblem(Object error) =>
    '$error'.replaceFirst(RegExp(r'^(?:Bad state|StateError|Exception): '), '');
