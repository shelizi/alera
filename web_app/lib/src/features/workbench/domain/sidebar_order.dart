/// The manual order after dropping [source] on [target], or null when nothing
/// moves. Every id in [known] gets a place: first as in [saved], then as
/// [visible], and the rest at the end.
List<String>? movedInSidebar({
  required List<String> saved,
  required Iterable<String> visible,
  required Iterable<String> known,
  required String source,
  required String target,
}) {
  final all = known.toSet();
  final order = {...saved, ...visible, ...all}.where(all.contains).toList();
  final from = order.indexOf(source);
  final to = order.indexOf(target);
  if (from < 0 || to < 0 || from == to) return null;
  // The target has moved up when the source came from above it, so the source
  // ends below it then and above it otherwise.
  return order
    ..removeAt(from)
    ..insert(to, source);
}
