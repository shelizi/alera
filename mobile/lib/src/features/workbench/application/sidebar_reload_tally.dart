/// How often a whole sidebar was read again and which Host events caused it,
/// for one line now and then. Only event names and counts, never what was read.
class SidebarReloadTally({DateTime Function()? clock}) {
  static const interval = Duration(minutes: 5);

  final DateTime Function() _clock = clock ?? DateTime.now;
  final Map<String, Set<String>> _pending = {};
  final Map<String, int> _reasons = {};
  DateTime? _since;
  int _reloads = 0;
  int _workspaces = 0;
  int _agents = 0;

  /// An event asked for the sidebar of [host] to be read again.
  void noted(String host, String event) =>
      (_pending[host] ??= <String>{}).add(event);

  /// What a read that starts now answers. Events that arrive while it runs
  /// belong to the next one.
  Set<String> started(String host) =>
      _pending.remove(host) ?? const <String>{'direct'};

  /// Counts a finished read. Returns the line to write when one is due.
  String? loaded(
    Set<String> reasons, {
    required int workspaces,
    required int agents,
  }) {
    final now = _clock();
    final since = _since ??= now;
    _reloads++;
    for (final reason in reasons) {
      _reasons[reason] = (_reasons[reason] ?? 0) + 1;
    }
    if (workspaces > _workspaces) _workspaces = workspaces;
    if (agents > _agents) _agents = agents;
    final took = now.difference(since);
    if (took < interval) return null;
    final causes = [
      for (final name in _reasons.keys.toList()..sort())
        '$name:${_reasons[name]}',
    ].join(',');
    final line =
        'sidebar reloads seconds=${took.inSeconds} reloads=$_reloads '
        'reasons=$causes workspaces=$_workspaces agents=$_agents';
    _since = null;
    _reloads = 0;
    _workspaces = 0;
    _agents = 0;
    _reasons.clear();
    return line;
  }
}

/// One count for the whole app: a read replaces its provider, so the provider
/// cannot keep it.
final SidebarReloadTally sidebarReloads = SidebarReloadTally();
