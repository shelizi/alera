import 'dart:async';

import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// Persists selected canonical Agent type keys for shared filter bars.
abstract interface class AgentTypeFilterStore {
  Future<Set<String>> load();
  Future<void> save(Set<String> keys);
}

/// Canonicalizes a raw Agent type identifier using an optional descriptor
/// lookup. Blank values resolve to `'unknown'` so they remain filterable.
String normalizeAgentFilterKey(
  String raw, {
  String Function(String agentType)? canonical,
}) {
  final trimmed = raw.trim();
  if (trimmed.isEmpty) return 'unknown';
  final resolved = (canonical?.call(trimmed) ?? trimmed).trim().toLowerCase();
  return resolved.isEmpty ? 'unknown' : resolved;
}

/// Display name for one canonical Agent filter key.
String resolveAgentFilterLabel(
  BuildContext context,
  String key, {
  String Function(String agentType)? displayName,
}) {
  if (key == 'unknown') return managementText(context, 'Unknown');
  final label = displayName?.call(key).trim();
  if (label != null && label.isNotEmpty) return label;
  return key;
}

/// One toggleable Agent type chip in a list, dashboard, or room board.
class AgentTypeFilterOption {
  const AgentTypeFilterOption({
    required this.key,
    required this.label,
    required this.count,
    required this.selected,
  });

  final String key;
  final String label;
  final int count;
  final bool selected;
}

/// Builds deterministic filter options from [rawTypes] (typically the items
/// matching all other active filters). Selected keys missing from [rawTypes]
/// remain visible with count 0 so users can tell why results are filtered out.
List<AgentTypeFilterOption> buildAgentTypeFilterOptions({
  required Iterable<String> rawTypes,
  required Set<String> selected,
  required String Function(String key) labelForKey,
  String Function(String agentType)? canonical,
}) {
  final counts = <String, int>{};
  for (final raw in rawTypes) {
    final key = normalizeAgentFilterKey(raw, canonical: canonical);
    counts[key] = (counts[key] ?? 0) + 1;
  }
  for (final key in selected) {
    counts.putIfAbsent(key, () => 0);
  }
  final options = [
    for (final MapEntry(:key, :value) in counts.entries)
      AgentTypeFilterOption(
        key: key,
        label: labelForKey(key),
        count: value,
        selected: selected.contains(key),
      ),
  ];
  options.sort((a, b) {
    final aUnknown = a.key == 'unknown' ? 1 : 0;
    final bUnknown = b.key == 'unknown' ? 1 : 0;
    if (aUnknown != bUnknown) return aUnknown - bUnknown;
    final byLabel = a.label.toLowerCase().compareTo(b.label.toLowerCase());
    return byLabel != 0 ? byLabel : a.key.compareTo(b.key);
  });
  return options;
}

/// Shared multi-select Agent type filter state for lists, dashboards, and the
/// room board. An empty selection means show all Agent types.
class AgentTypeFilterController extends ChangeNotifier {
  AgentTypeFilterController({AgentTypeFilterStore? store, Set<String>? initial})
    : _store = store,
      _selected = {
        for (final key in initial ?? const <String>{})
          normalizeAgentFilterKey(key),
      };

  final AgentTypeFilterStore? _store;
  Set<String> _selected;
  bool _loaded = false;
  bool _dirty = false;
  Future<void>? _loading;

  Set<String> get selected => Set<String>.unmodifiable(_selected);
  bool get isActive => _selected.isNotEmpty;

  /// Loads the previously saved selection once. Never overwrites a selection
  /// the user already changed while loading was in flight.
  Future<void> load() {
    if (_loaded) return Future<void>.value();
    final pending = _loading;
    if (pending != null) return pending;
    final store = _store;
    if (store == null) {
      _loaded = true;
      return Future<void>.value();
    }
    final future = () async {
      try {
        final saved = await store.load();
        if (!_dirty) {
          final normalized = {
            for (final key in saved) normalizeAgentFilterKey(key),
          };
          if (normalized.length != _selected.length ||
              !_selected.containsAll(normalized)) {
            _selected = normalized;
            notifyListeners();
          }
        }
      } on Object {
        // Unreadable preferences fall back to showing all types.
      } finally {
        _loaded = true;
        _loading = null;
      }
    }();
    _loading = future;
    return future;
  }

  bool matches(
    String rawType, {
    String Function(String agentType)? canonical,
  }) {
    if (_selected.isEmpty) return true;
    return _selected.contains(
      normalizeAgentFilterKey(rawType, canonical: canonical),
    );
  }

  void toggle(String key) {
    final normalized = normalizeAgentFilterKey(key);
    final next = Set<String>.from(_selected);
    if (!next.add(normalized)) {
      next.remove(normalized);
    }
    _apply(next);
  }

  void clear() {
    if (_selected.isEmpty) return;
    _apply(<String>{});
  }

  void _apply(Set<String> next) {
    _dirty = true;
    _selected = next;
    notifyListeners();
    final store = _store;
    if (store != null) {
      unawaited(
        store.save(Set<String>.unmodifiable(next)).catchError((Object _) {}),
      );
    }
  }
}

/// Multi-select chip bar showing icon, label, and count for each present (or
/// active) Agent type, plus a one-click clear action.
class AgentTypeFilterBar extends StatelessWidget {
  const AgentTypeFilterBar({
    super.key,
    required this.options,
    required this.onToggle,
    required this.onClear,
    this.agentIcon,
    this.keyPrefix = 'agent-type-filter',
    this.clearLabel,
  });

  final List<AgentTypeFilterOption> options;
  final ValueChanged<String> onToggle;
  final VoidCallback onClear;
  final Widget Function(String provider, double size)? agentIcon;
  final String keyPrefix;
  final String? clearLabel;

  @override
  Widget build(BuildContext context) {
    if (options.isEmpty) return const SizedBox.shrink();
    final hasSelection = options.any((option) => option.selected);
    return Wrap(
      key: ValueKey('$keyPrefix-bar'),
      spacing: 6,
      runSpacing: 4,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        for (final option in options)
          FilterChip(
            key: ValueKey('$keyPrefix-${option.key}'),
            visualDensity: VisualDensity.compact,
            showCheckmark: false,
            selected: option.selected,
            avatar: option.key == 'unknown' || agentIcon == null
                ? const Icon(Icons.smart_toy_outlined, size: 14)
                : agentIcon!(option.key, 14),
            label: Text('${option.label} (${option.count})'),
            onSelected: (_) => onToggle(option.key),
          ),
        if (hasSelection)
          TextButton(
            key: ValueKey('$keyPrefix-clear'),
            style: TextButton.styleFrom(
              visualDensity: VisualDensity.compact,
              padding: const EdgeInsets.symmetric(horizontal: 8),
            ),
            onPressed: onClear,
            child: Text(clearLabel ?? managementText(context, 'Clear Filter')),
          ),
      ],
    );
  }
}

/// Shown when the active Agent type filter hides every item, so empty results
/// never look like missing data.
class FilteredAgentTypesEmptyState extends StatelessWidget {
  const FilteredAgentTypesEmptyState({
    super.key,
    required this.selectedLabels,
    required this.onClear,
    this.keyPrefix = 'agent-type-filter',
    this.message,
    this.clearLabel,
  });

  final List<String> selectedLabels;
  final VoidCallback onClear;
  final String keyPrefix;
  final String? message;
  final String? clearLabel;

  @override
  Widget build(BuildContext context) {
    final text =
        message ??
        managementText(
          context,
          'No items match the selected Agent types: {types}.',
          {'types': selectedLabels.join(', ')},
        );
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Text(
              text,
              textAlign: TextAlign.center,
              style: Theme.of(context).textTheme.bodySmall,
            ),
            const SizedBox(height: 8),
            OutlinedButton(
              key: ValueKey('$keyPrefix-empty-clear'),
              onPressed: onClear,
              child: Text(
                clearLabel ?? managementText(context, 'Clear Filter'),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
