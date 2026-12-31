/// Host state snapshot for the Agent Terminal quick model/effort menu.
class TerminalModelMenuState {
  const TerminalModelMenuState({
    required this.workspaceId,
    required this.tabId,
    required this.sessionId,
    required this.sessionInstanceId,
    required this.agentType,
    required this.agentName,
    this.currentModel,
    this.currentEffort,
    this.currentSource = 'unknown',
    this.supportsModel = false,
    this.supportsEffort = false,
    this.method = 'unsupported',
    this.persistsDefaults = false,
    this.readsBack = false,
    this.supportReason,
    this.models = const [],
    this.efforts = const [],
    this.modelsComplete = false,
    this.modelsWarming = false,
    this.modelsProblem,
    this.pending,
    this.lastResult,
  });

  factory TerminalModelMenuState.fromJson(Map<String, Object?> json) {
    final current = _map(json['current']);
    final supported = _map(json['supported']);
    final available = _map(json['available']);
    final pendingJson = json['pending'];
    final lastJson = json['lastResult'];
    return TerminalModelMenuState(
      workspaceId: json['workspaceId'] as String? ?? '',
      tabId: json['tabId'] as String? ?? '',
      sessionId: json['sessionId'] as String? ?? '',
      sessionInstanceId: (json['sessionInstanceId'] as num?)?.toInt() ?? 0,
      agentType: json['agentType'] as String? ?? '',
      agentName: json['agentName'] as String? ?? '',
      currentModel: current['model'] as String?,
      currentEffort: current['effort'] as String?,
      currentSource: current['source'] as String? ?? 'unknown',
      supportsModel: supported['model'] == true,
      supportsEffort: supported['effort'] == true,
      method: supported['method'] as String? ?? 'unsupported',
      persistsDefaults: supported['persistsDefaults'] == true,
      readsBack: supported['readsBack'] == true,
      supportReason: supported['reason'] as String?,
      models: [
        for (final item in _list(available['models']))
          TerminalModelChoice.fromJson(item),
      ],
      efforts: [
        for (final item in (available['efforts'] as List? ?? const []))
          if (item is String && item.isNotEmpty) item,
      ],
      modelsComplete: available['complete'] == true,
      modelsWarming: available['warming'] == true,
      modelsProblem: available['problem'] as String?,
      pending: pendingJson is Map
          ? TerminalModelPending.fromJson(
              Map<String, Object?>.from(pendingJson),
            )
          : null,
      lastResult: lastJson is Map
          ? TerminalModelResult.fromJson(Map<String, Object?>.from(lastJson))
          : null,
    );
  }

  final String workspaceId;
  final String tabId;
  final String sessionId;
  final int sessionInstanceId;
  final String agentType;
  final String agentName;
  final String? currentModel;
  final String? currentEffort;
  final String currentSource;
  final bool supportsModel;
  final bool supportsEffort;
  final String method;
  final bool persistsDefaults;
  final bool readsBack;
  final String? supportReason;
  final List<TerminalModelChoice> models;
  final List<String> efforts;
  final bool modelsComplete;
  final bool modelsWarming;
  final String? modelsProblem;
  final TerminalModelPending? pending;
  final TerminalModelResult? lastResult;

  bool get canSwitch => supportsModel || supportsEffort;

  /// Its menu sets both together, so a model needs a thinking level too.
  bool get choosesTogether => method == 'pickerMenu';

  /// Short chip text (`model · effort`, `model`, or `effort`), or null when
  /// unknown so the UI can show the localized `'Model'` fallback.
  String? get chipLabel {
    final parts = [
      if (currentModel != null && currentModel!.isNotEmpty) currentModel!,
      if (currentEffort != null && currentEffort!.isNotEmpty) currentEffort!,
    ];
    return parts.isEmpty ? null : parts.join(' · ');
  }

  List<String> effortsForModel(String? modelId) {
    if (modelId != null) {
      for (final item in models) {
        if (item.id == modelId && item.efforts != null) {
          return item.efforts!;
        }
      }
    }
    return efforts;
  }
}

class TerminalModelChoice {
  const TerminalModelChoice({
    required this.id,
    required this.name,
    this.efforts,
    this.cost,
    this.paid = false,
  });

  factory TerminalModelChoice.fromJson(Map<String, Object?> json) =>
      TerminalModelChoice(
        id: json['id'] as String? ?? '',
        name: json['name'] as String? ?? (json['id'] as String? ?? ''),
        efforts: switch (json['efforts']) {
          final List<Object?> list => [
            for (final item in list)
              if (item is String && item.isNotEmpty) item,
          ],
          _ => null,
        },
        cost: json['cost'] as String?,
        paid: json['paid'] == true,
      );

  final String id;
  final String name;
  final List<String>? efforts;

  /// What the Agent says about the price, or null when it says nothing.
  final String? cost;
  final bool paid;
}

class TerminalModelPending {
  const TerminalModelPending({
    required this.status,
    this.model,
    this.effort,
    this.waitReason,
    this.inputUnreadable = false,
  });

  factory TerminalModelPending.fromJson(Map<String, Object?> json) =>
      TerminalModelPending(
        status: json['status'] as String? ?? 'queued',
        model: json['model'] as String?,
        effort: json['effort'] as String?,
        waitReason: json['waitReason'] as String?,
        inputUnreadable: json['inputUnreadable'] == true,
      );

  final String status;
  final String? model;
  final String? effort;
  final String? waitReason;

  /// The Host cannot tell whether the input is empty. It also sends the reason
  /// `inputNotEmpty`, for apps that do not know this.
  final bool inputUnreadable;
}

class TerminalModelResult {
  const TerminalModelResult({
    required this.status,
    this.model,
    this.effort,
    this.reason,
    this.unchanged = false,
  });

  factory TerminalModelResult.fromJson(Map<String, Object?> json) =>
      TerminalModelResult(
        status: json['status'] as String? ?? '',
        model: json['model'] as String?,
        effort: json['effort'] as String?,
        reason: json['reason'] as String?,
        unchanged: json['unchanged'] == true,
      );

  final String status;
  final String? model;
  final String? effort;
  final String? reason;

  /// Certain that the Agent still uses what it used before.
  final bool unchanged;
}

Map<String, Object?> _map(Object? value) =>
    value is Map ? Map<String, Object?>.from(value) : const {};

List<Map<String, Object?>> _list(Object? value) => value is List
    ? [
        for (final item in value)
          if (item is Map) Map<String, Object?>.from(item),
      ]
    : const [];
