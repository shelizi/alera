/// Mirrors desktop's stable-ID ordering: ranked entries first, then new
/// entries by case-insensitive name and ID.
Map<String, int> manualSidebarPositions(List<String> ids) => {
  for (var i = 0; i < ids.length; i++) ids[i]: i,
};

int compareManualSidebarItems(
  String leftId,
  String rightId,
  String leftName,
  String rightName,
  Map<String, int> positions,
) {
  final left = positions[leftId];
  final right = positions[rightId];
  if (left != null && right != null) return left.compareTo(right);
  if (left != null) return -1;
  if (right != null) return 1;
  final byName = leftName.toLowerCase().compareTo(rightName.toLowerCase());
  return byName != 0 ? byName : leftId.compareTo(rightId);
}

/// Replace only the IDs represented by the editor. Archived or unavailable
/// IDs retain their slots; new IDs append. Never change Git paths or relations.
List<String> mergeManualSidebarOrder({
  required List<String> savedOrder,
  required List<String> originalIds,
  required List<String> orderedIds,
}) {
  final known = originalIds.toSet();
  if (known.length != originalIds.length ||
      orderedIds.toSet().length != orderedIds.length ||
      known.length != orderedIds.length ||
      !known.containsAll(orderedIds) ||
      known.any((id) => id.trim().isEmpty)) {
    throw StateError('Manual order must contain exactly the observed IDs.');
  }
  final baseline = <String>{...savedOrder, ...originalIds};
  final replacement = orderedIds.iterator;
  return List.unmodifiable([
    for (final id in baseline)
      if (known.contains(id)) (replacement..moveNext()).current else id,
  ]);
}
