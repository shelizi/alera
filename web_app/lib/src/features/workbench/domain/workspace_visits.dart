/// The workspaces opened one after the other, for Go Back and Go Forward.
class const WorkspaceVisits({
  final List<String> ids = const [],

  /// Which of [ids] is open.
  final int at = -1,
}) {
  static const _limit = 100;

  String? get current => at < 0 ? null : ids[at];

  /// Opening another workspace drops what Go Forward would have led to.
  WorkspaceVisits visit(String id) {
    if (id == current) return this;
    final next = [...ids.take(at + 1), id];
    final kept = next.length > _limit
        ? next.sublist(next.length - _limit)
        : next;
    return WorkspaceVisits(ids: kept, at: kept.length - 1);
  }

  /// The nearest visit in the direction of [step], 1 or -1, that still
  /// [exists]. Null when there is none.
  WorkspaceVisits? move(int step, bool Function(String id) exists) {
    for (var index = at + step; index >= 0 && index < ids.length;) {
      if (ids[index] != current && exists(ids[index])) {
        return WorkspaceVisits(ids: ids, at: index);
      }
      index += step;
    }
    return null;
  }
}
