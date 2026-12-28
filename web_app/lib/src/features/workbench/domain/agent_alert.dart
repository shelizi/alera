import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_mobile/remote_client.dart';

/// The terminal an alert is about.
typedef AgentTabAddress = ({String workspaceId, String tabId});

/// A system notification about one Agent. Never holds prompts or answers,
/// because the system may keep it and show it on a locked screen.
class const AgentAlert({
  /// A newer alert with the same one replaces the older.
  required final String tag,
  required final String title,
  required final String body,

  /// The terminal it is about, if it is about one.
  final AgentTabAddress? address,
}) {
  factory of(MobileAgentFeedRow row, Translate tr) {
    final name = agentDisplayName(row.agentType);
    final workspace = row.workspace.name;
    return AgentAlert(
      tag: row.tabId,
      address: (workspaceId: row.workspace.id, tabId: row.tabId),
      title: row.group == .needsYou
          ? tr('{agent} needs attention', {'agent': name})
          : tr('{agent} finished', {'agent': name}),
      body: workspace.toLowerCase() == row.projectName.toLowerCase()
          ? tr('Workspace {workspace}', {'workspace': workspace})
          : tr('Workspace {workspace} in {project}', {
              'workspace': workspace,
              'project': row.projectName,
            }),
    );
  }
}

/// What the user wants to be told about. Off until they ask for it.
class const AgentAlertChoice({
  final bool needsYou = false,
  final bool finished = false,
}) {
  factory fromJson(Map<String, Object?> json) => AgentAlertChoice(
    needsYou: json['needsYou'] == true,
    finished: json['finished'] == true,
  );

  Map<String, Object?> toJson() => {'needsYou': needsYou, 'finished': finished};

  bool wants(MobileAgentFeedGroup group) => switch (group) {
    .needsYou => needsYou,
    .finished => finished,
    .working => false,
  };
}

/// Finds the Agents that began to wait or finished since the last look.
class AgentAlertTracker(final DateTime Function() _now) {
  /// An Agent can ask once per approval, which would be a column of alerts.
  static const cooldown = Duration(seconds: 60);

  Map<String, (MobileAgentFeedGroup, int)>? _seen;
  final _alerted = <(String, MobileAgentFeedGroup), DateTime>{};

  /// The first look only learns what is already there.
  List<MobileAgentFeedRow> look(
    Iterable<MobileAgentFeedRow> rows,
    AgentAlertChoice choice,
  ) {
    final seen = _seen;
    _seen = {...?seen, for (final row in rows) row.tabId: (row.group, row.at)};
    if (seen == null) return const [];
    final now = _now();
    return [
      for (final row in rows)
        if (choice.wants(row.group) &&
            seen[row.tabId] != (row.group, row.at) &&
            // Closing an Agent leaves its last turn behind.
            row.presence != null &&
            !row.interrupted &&
            // Another device may have shown the result already.
            (row.group == .needsYou || row.entry == null || row.unread) &&
            _due((row.tabId, row.group), now))
          row,
    ];
  }

  bool _due((String, MobileAgentFeedGroup) key, DateTime now) {
    final last = _alerted[key];
    if (last != null && now.difference(last) < cooldown) return false;
    _alerted[key] = now;
    return true;
  }
}

/// What the browser offers to reach a user who looks elsewhere.
abstract interface class AgentAlertPort {
  String? readChoice();
  void writeChoice(String choice);

  /// Whether the user has this page in front of them.
  bool get isWatched;

  bool get isAllowed;

  /// Asks the user, unless they have already decided. Only works while a click
  /// is handled.
  Future<bool> requestPermission();

  /// False when this browser cannot show it. [onOpen] runs when it is clicked.
  bool show(AgentAlert alert, {required void Function() onOpen});

  /// How many Agents want attention, for the icon and title of the page.
  void showCount(int count);
}
