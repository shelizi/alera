import 'package:alera/src/features/agent_status/domain/agent_status.dart';

/// The last finished turn of the Agent in one tab, kept by the Host. What the
/// Agent does right now comes from its live status instead.
///
/// Times are microseconds since 1970, compared exactly with the start of the
/// done state.
class const AgentActivityEntry({
  required final String tabId,
  required final String sessionId,
  required final AgentType agentType,
  required final int finishedAt,
  final int readAt = 0,
  final int clearedAt = 0,
  final bool interrupted = false,
  final bool assigned = false,
  final String preview = '',
}) {
  bool get unread => readAt < finishedAt;
  bool get cleared => clearedAt >= finishedAt;

  static AgentActivityEntry? decode(Object? value) {
    if (value is! Map) return null;
    final type = AgentType.values
        .where((type) => type.key == value['agentType'])
        .firstOrNull;
    final tabId = value['tabId'];
    final sessionId = value['sessionId'];
    final finishedAt = value['finishedAt'];
    if (type == null ||
        tabId is! String ||
        sessionId is! String ||
        finishedAt is! int) {
      return null;
    }
    int time(String key) => value[key] is int ? value[key] as int : 0;
    return AgentActivityEntry(
      tabId: tabId,
      sessionId: sessionId,
      agentType: type,
      finishedAt: finishedAt,
      readAt: time('readAt'),
      clearedAt: time('clearedAt'),
      interrupted: value['interrupted'] == true,
      assigned: value['assigned'] == true,
      preview: value['preview'] is String ? value['preview'] as String : '',
    );
  }

  /// What the Host makes of [mark] for a turn that ended at [at].
  AgentActivityEntry marked(AgentActivityMark mark, int at) {
    final seen = at < finishedAt ? at : finishedAt;
    var read = readAt;
    var clear = clearedAt;
    switch (mark) {
      case AgentActivityMark.read:
        if (seen > read) read = seen;
      case AgentActivityMark.unread:
        if (at == finishedAt && !unread) read = finishedAt - 1;
      case AgentActivityMark.clear:
        if (seen > read) read = seen;
        if (seen > clear) clear = seen;
    }
    return AgentActivityEntry(
      tabId: tabId,
      sessionId: sessionId,
      agentType: agentType,
      finishedAt: finishedAt,
      readAt: read,
      clearedAt: clear,
      interrupted: interrupted,
      assigned: assigned,
      preview: preview,
    );
  }
}

enum AgentActivityMark(final String method) {
  read('agentActivity.markRead'),
  unread('agentActivity.markUnread'),
  clear('agentActivity.clear'),
}

typedef AgentActivityTurn = ({String tabId, int finishedAt});
