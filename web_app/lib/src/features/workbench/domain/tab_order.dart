/// [tabs] with the pinned ones first and otherwise in the order of [saved],
/// which holds their keys. Tabs it does not know stay behind those it does.
List<T> arrangeTabs<T>(
  List<T> tabs, {
  required List<String> saved,
  required String Function(T tab) keyOf,
  required bool Function(T tab) isPinned,
}) {
  final positions = {
    for (var index = 0; index < saved.length; index++) saved[index]: index,
  };
  // List.sort is not stable, so the original position decides between equals.
  final ranked =
      [
        for (var index = 0; index < tabs.length; index++)
          (
            tab: tabs[index],
            pinned: isPinned(tabs[index]) ? 0 : 1,
            saved: positions[keyOf(tabs[index])] ?? saved.length,
            index: index,
          ),
      ]..sort((a, b) {
        final pinned = a.pinned.compareTo(b.pinned);
        if (pinned != 0) return pinned;
        final order = a.saved.compareTo(b.saved);
        return order != 0 ? order : a.index.compareTo(b.index);
      });
  return [for (final rank in ranked) rank.tab];
}

/// [keys] with [moved] taken to the [gap] between the tabs of [group], where 0
/// is before the first of them.
List<String> moveTab(
  List<String> keys,
  String moved, {
  required List<String> group,
  required int gap,
}) {
  final behind = group.skip(gap).where((key) => key != moved).firstOrNull;
  final before = group.where((key) => key != moved).lastOrNull;
  final rest = [...keys]..remove(moved);
  return rest..insert(
    behind != null
        ? rest.indexOf(behind)
        : before != null
        ? rest.indexOf(before) + 1
        : rest.length,
    moved,
  );
}
