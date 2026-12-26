import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';

const mobileAgentActivityCapability = 'mobileAgentActivityV1';

/// The Host refuses a longer request.
const mobileAgentActivityMarkLimit = 1000;

typedef MobileAgentTurn = ({String tabId, int finishedAt});

enum MobileAgentActivityMark(final String method) {
  read('agentActivity.markRead'),
  unread('agentActivity.markUnread'),
  clear('agentActivity.clear'),
}

/// Finished turns, kept by the Host for every window and device.
abstract interface class MobileAgentActivityClient {
  Stream<MobileRuntimeEvent> get events;
  bool get supportsAgentActivity;
  Future<List<MobileAgentActivity>> listAgentActivity();
  Future<void> markAgentActivity(
    MobileAgentActivityMark mark,
    List<MobileAgentTurn> turns,
  );
}

/// The last finished turn of the Agent in one tab. What the Agent does right
/// now comes from its presence instead.
///
/// Times are microseconds since 1970, compared exactly with the start of the
/// done state.
class const MobileAgentActivity({
  required final String tabId,
  required final String sessionId,
  required final String agentType,
  required final int finishedAt,
  final String workspaceId = '',
  final String title = '',
  final int readAt = 0,
  final int clearedAt = 0,
  final bool interrupted = false,
  final bool assigned = false,
  final String preview = '',
}) {
  bool get unread => readAt < finishedAt;
  bool get cleared => clearedAt >= finishedAt;
  MobileAgentTurn get turn => (tabId: tabId, finishedAt: finishedAt);

  static MobileAgentActivity? decode(Object? value) {
    if (value is! Map) return null;
    final tabId = value['tabId'];
    final sessionId = value['sessionId'];
    final agentType = value['agentType'];
    final finishedAt = value['finishedAt'];
    if (tabId is! String ||
        sessionId is! String ||
        agentType is! String ||
        finishedAt is! int) {
      return null;
    }
    int time(String key) => value[key] is int ? value[key] as int : 0;
    String text(String key) => value[key] is String ? value[key] as String : '';
    return MobileAgentActivity(
      tabId: tabId,
      sessionId: sessionId,
      agentType: agentType,
      finishedAt: finishedAt,
      workspaceId: text('workspaceId'),
      title: text('title'),
      readAt: time('readAt'),
      clearedAt: time('clearedAt'),
      interrupted: value['interrupted'] == true,
      assigned: value['assigned'] == true,
      preview: text('preview'),
    );
  }

  /// What the Host makes of [mark] for a turn that ended at [at].
  MobileAgentActivity marked(MobileAgentActivityMark mark, int at) {
    final seen = at < finishedAt ? at : finishedAt;
    var read = readAt;
    var clear = clearedAt;
    switch (mark) {
      case MobileAgentActivityMark.read:
        if (seen > read) read = seen;
      case MobileAgentActivityMark.unread:
        if (at == finishedAt && !unread) read = finishedAt - 1;
      case MobileAgentActivityMark.clear:
        if (seen > read) read = seen;
        if (seen > clear) clear = seen;
    }
    return MobileAgentActivity(
      tabId: tabId,
      sessionId: sessionId,
      agentType: agentType,
      finishedAt: finishedAt,
      workspaceId: workspaceId,
      title: title,
      readAt: read,
      clearedAt: clear,
      interrupted: interrupted,
      assigned: assigned,
      preview: preview,
    );
  }
}
