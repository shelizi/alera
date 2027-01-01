/// What a message that Alera sent to a Bot is about, so a chat can name it
/// without showing its words. The Host says it in the `wake` field of the
/// event. Messages of an earlier Host are read from their text.
library;

/// The kinds of [ManagementReminderItem] that only remind and report nothing.
const _routine = {
  'unaccepted',
  'longRunning',
  'shared',
  'timer',
  'todo',
  'idle',
  'quota',
  'autoCheck',
  'background',
};

const _kinds = {
  ..._routine,
  'report',
  'reply',
  'needsYou',
  'check',
  'failed',
  'stopped',
  'uncertain',
  'undelivered',
  'stalled',
  'quotaPaused',
  'remoteWork',
  'peerWork',
  'typed',
  'terminalAnswer',
  'unconfirmedInput',
};

class ManagementReminderItem {
  const ManagementReminderItem(
    this.kind, {
    this.agent,
    this.title,
    this.count,
    this.remaining,
  });
  final String kind;
  final String? agent;
  final String? title;

  /// The open todos.
  final int? count;

  /// What is left of a quota, such as `25%`.
  final String? remaining;

  bool get routine => _routine.contains(kind);
}

class ManagementReminder {
  const ManagementReminder(this.items, {this.at});

  /// Never empty.
  final List<ManagementReminderItem> items;

  /// When Alera sent it. An earlier Host did not say.
  final DateTime? at;

  bool get routine => items.every((item) => item.routine);

  /// The item that names the message: the first that is no mere reminder.
  ManagementReminderItem get first =>
      items.where((item) => !item.routine).firstOrNull ?? items.first;

  /// Null when neither [wake] nor [text] says what this is.
  static ManagementReminder? read(Object? wake, String text) {
    if (wake is Map && wake['items'] is List) {
      final items = [
        for (final raw in wake['items'] as List)
          if (raw is Map && _kinds.contains(raw['kind']))
            ManagementReminderItem(
              raw['kind'] as String,
              agent: _word(raw['agent']),
              title: _word(raw['title']),
              count: raw['count'] is int ? raw['count'] as int : null,
              remaining: _word(raw['remaining']),
            ),
      ];
      final at = wake['at'];
      if (items.isNotEmpty) {
        return ManagementReminder(
          List.unmodifiable(items),
          at: at is String ? DateTime.tryParse(at) : null,
        );
      }
    }
    final items = _fromText(text);
    return items.isEmpty ? null : ManagementReminder(List.unmodifiable(items));
  }
}

String? _word(Object? value) =>
    value is String && value.trim().isNotEmpty ? value.trim() : null;

/// The answer of a Bot that has nothing to tell. Same rule as the Host.
bool managementIsAllWell(String text) =>
    text.replaceAll(_edges, '').toUpperCase() == 'ALERA_OK';

/// Whether [text] may still become that answer while it is written.
bool managementBeginsAllWell(String text) {
  final said = text.trim();
  return said.isNotEmpty && 'ALERA_OK'.startsWith(said);
}

final _edges = RegExp(r'^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$', unicode: true);
final _workerWords = RegExp(
  r'<worker-report>[\s\S]*?(</worker-report>|$)',
  caseSensitive: false,
);
const _reminderLabels = {
  'Timer: ': 'timer',
  'Todo: ': 'todo',
  'Idle agents: ': 'idle',
  'Work on another computer: ': 'remoteWork',
  'Work from another computer: ': 'peerWork',
};
const _statusStarts = {
  'working continuously for': 'longRunning',
  'reported, and the user asks': 'check',
  'reported ': 'unaccepted',
  'reported': 'report',
  'it asked the user': 'needsYou',
  'waiting for an answer': 'needsYou',
  'nothing heard since it started': 'needsYou',
  'reset time arrived': 'needsYou',
  'it answered your message': 'reply',
  'the Bot never got it': 'failed',
  'could not start': 'failed',
  'unknown,': 'uncertain',
  'its Terminal closed': 'stopped',
  'stopped before': 'stopped',
  'working, but silent': 'stalled',
  'working, and not alone': 'shared',
  'a queued message': 'undelivered',
  'paused because': 'quotaPaused',
  'the user typed': 'typed',
  'the user answered': 'terminalAnswer',
  'somebody typed': 'unconfirmedInput',
};

List<ManagementReminderItem> _fromText(String text) {
  if (text.startsWith('[Alera] Automatic check')) {
    return const [ManagementReminderItem('autoCheck')];
  }
  if (text.startsWith('[Alera] Something you left running')) {
    return const [ManagementReminderItem('background')];
  }
  final work = text.startsWith('[Alera] Work update.');
  if (!work &&
      !text.startsWith('[Alera] Reminder.') &&
      !text.startsWith('[Alera] Quota alert.')) {
    return const [];
  }
  // What workers and the user said is quoted and must name nothing.
  final lines = [
    for (final line in text.replaceAll(_workerWords, '').split('\n'))
      if (!line.startsWith('> ')) line.trimRight(),
  ];
  final items = <ManagementReminderItem>[];
  String? title;
  String? kind;
  String? quotaAgent;
  var todos = -1;
  var inAssignment = false;
  for (var i = 0; i < lines.length; i++) {
    final line = lines[i];
    if (line.startsWith('Assignment: ')) {
      (inAssignment, title, kind) = (true, null, null);
    } else if (inAssignment && line.startsWith('Title: ')) {
      title = line.substring(7);
    } else if (inAssignment && line.startsWith('Status: ')) {
      final status = line.substring(8);
      kind = _statusStarts.entries
          .where((entry) => status.startsWith(entry.key))
          .firstOrNull
          ?.value;
    } else if (inAssignment &&
        (line.startsWith('Agent: ') || line.startsWith('Bot: '))) {
      if (kind != null) {
        items.add(
          ManagementReminderItem(
            kind,
            agent: _word(line.substring(line.indexOf(' ') + 1)),
            title: _word(title),
          ),
        );
      }
      inAssignment = false;
    } else if (line.startsWith('- Agent: ')) {
      quotaAgent = line.substring(9);
    } else if (quotaAgent != null && line.startsWith('  Remaining: ')) {
      items.add(
        ManagementReminderItem(
          'quota',
          agent: _word(quotaAgent),
          remaining: _word(line.substring(13).split(' ').first),
        ),
      );
      quotaAgent = null;
    } else if (i > 0 && lines[i - 1].isEmpty) {
      // A reminder has an empty line before it, the lines of its body do not.
      for (final entry in _reminderLabels.entries) {
        if (!line.startsWith(entry.key)) continue;
        if (entry.value == 'todo') todos = items.length;
        items.add(
          ManagementReminderItem(
            entry.value,
            title: _word(line.substring(entry.key.length)),
          ),
        );
      }
    }
  }
  if (todos >= 0) {
    final open = lines
        .where((line) => RegExp(r'^\d+\. \[').hasMatch(line))
        .length;
    if (open > 0) {
      items[todos] = ManagementReminderItem(
        'todo',
        title: items[todos].title,
        count: open,
      );
    }
  }
  return items;
}
