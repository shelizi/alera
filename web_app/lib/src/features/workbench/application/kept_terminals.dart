import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/version/application/page_work.dart';
import 'package:alera_web/src/features/workbench/application/web_terminal_session.dart';

/// The terminals shown last, over all workspaces of one connection, so that
/// coming back to one shows its screen at once.
///
/// Only the screen is kept. The Host sends nothing for it, because output that
/// nobody sees would slow the page down, and because a terminal that stays
/// attached would keep the desktop at the width of a phone.
class KeptTerminals({
  required final MobileTerminalClient _client,
  final PageWork? work,
}) {
  static const limit = 5;

  /// By tab, the one left longest ago first.
  final _kept = <String, ({String workspaceId, WebTerminalSession session})>{};
  bool _closed = false;

  /// The terminal of [tabId], attached or about to be. The caller owns it until
  /// it gives it back with [keep].
  WebTerminalSession take(String tabId) {
    final session =
        _kept.remove(tabId)?.session ??
        WebTerminalSession(client: _client, tabId: tabId, work: work);
    session.attach().ignore();
    return session;
  }

  /// Takes back a terminal nobody sees anymore.
  void keep(String workspaceId, WebTerminalSession session) {
    // One that never showed anything, or failed, is better opened anew.
    if (_closed || session.phase.value != .ready) return session.dispose();
    session.release();
    _kept.remove(session.tabId)?.session.dispose();
    _kept[session.tabId] = (workspaceId: workspaceId, session: session);
    if (_kept.length > limit) _kept.remove(_kept.keys.first)?.session.dispose();
  }

  /// Drops those of [workspaceId] whose tab is not among [open] anymore.
  void forgetClosed(String workspaceId, Set<String> open) =>
      _kept.removeWhere((tabId, kept) {
        final closed = kept.workspaceId == workspaceId && !open.contains(tabId);
        if (closed) kept.session.dispose();
        return closed;
      });

  /// Ends with the connection. What is given back later is not kept.
  void dispose() {
    _closed = true;
    for (final kept in _kept.values) {
      kept.session.dispose();
    }
    _kept.clear();
  }
}
