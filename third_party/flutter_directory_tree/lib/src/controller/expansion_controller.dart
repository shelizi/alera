// lib/src/controller/expansion_controller.dart
import 'dart:collection';

import 'package:directory_tree/directory_tree.dart';
import 'package:flutter/foundation.dart';

/// Manages the state of expanded folders.
///
/// Wraps an [ExpansionSet] and notifies listeners when the set changes.
/// Use [performBatch] to apply multiple changes (e.g., "Collapse All") while only
/// rebuilding the UI once.
class ExpansionController extends ChangeNotifier {
  /// Creates a controller with an optional initial state.
  ///
  /// * [initiallyExpanded]: A set of IDs that should be expanded by default.
  /// * [state]: A full [ExpansionSet] object (advanced usage).
  /// [trackChanges] exposes a bounded revision journal for consumers
  /// that incrementally flatten the tree. Externally owned states retain
  /// the original behavior, since they can change outside this controller.
  ExpansionController({
    Set<String>? initiallyExpanded,
    ExpansionSet? state,
    bool trackChanges = false,
  })  : _state = state ?? ExpansionSet(initiallyExpanded: initiallyExpanded),
        _journal = trackChanges && state == null ? _ExpansionJournal() : null;

  final ExpansionSet _state;
  final _ExpansionJournal? _journal;
  bool _batching = false;
  bool _dirty = false;

  /// Executes [updates] synchronously but defers listener notification until completion.
  ///
  /// Use this when modifying multiple nodes at once to prevent unnecessary re-renders.
  void performBatch(void Function() updates) {
    if (_batching) {
      updates();
      return;
    }
    _batching = true;
    try {
      updates();
    } finally {
      _batching = false;
      if (_dirty) {
        _dirty = false;
        notifyListeners();
      }
    }
  }

  /// Returns true if the folder with [id] is currently open.
  bool isExpanded(String id) => _state.isExpanded(id);

  /// Manually sets the expansion state of a specific node.
  ///
  /// Notifies listeners if the state actually changes.
  void setExpanded(String id, bool expanded) {
    final changed = _state.setExpanded(id, expanded);
    if (changed) _journal?.record(id);
    _markChanged(changed);
  }

  /// Inverts the expansion state of the node (open -> closed, or closed -> open).
  void toggle(String id) {
    final changed = _state.toggle(id);
    if (changed) _journal?.record(id);
    _markChanged(changed);
  }

  /// Expands all nodes in the provided [ids] list.
  ///
  /// Operations are batched to emit a single change notification.
  void expandAll(Iterable<String> ids) {
    performBatch(() {
      if (_journal == null) {
        _markChanged(_state.expandAll(ids));
      } else {
        for (final id in ids) {
          setExpanded(id, true);
        }
      }
    });
  }

  /// Closes all currently expanded folders.
  void collapseAll() {
    performBatch(() {
      final journal = _journal;
      if (journal != null) {
        final ids = _state.expandedIds;
        if (ids.length > _ExpansionJournal.capacity) {
          journal.invalidate();
        } else {
          for (final id in ids) {
            journal.record(id);
          }
        }
      }
      _markChanged(_state.collapseAll());
    });
  }

  /// Returns a live view of the set of currently expanded node IDs.
  Set<String> get expandedIds {
    final ids = _state.expandedIds;
    final journal = _journal;
    return journal == null ? ids : ExpansionChangeView._(ids, journal);
  }

  /// Keep only ids that still exist in the new tree.
  void retainWhere(bool Function(String id) test) {
    final journal = _journal;
    _markChanged(_state.retainWhere(journal == null
        ? test
        : (id) {
            final retain = test(id);
            if (!retain) journal.record(id);
            return retain;
          }));
  }

  /// Returns a snapshot of the current expansion state.
  ///
  /// Useful for saving/restoring state or debugging.
  ExpansionSet get state => ExpansionSet(initiallyExpanded: _state.expandedIds);

  void _markChanged(bool changed) {
    if (!changed) return;
    if (_batching) {
      _dirty = true;
    } else {
      notifyListeners();
    }
  }
}

/// Read-only live membership plus a captured revision of its controller.
/// Old views are revision tokens, not immutable membership snapshots.
/// Consumers must use [changesSince] or rebuild from current membership.
final class ExpansionChangeView extends UnmodifiableSetView<String> {
  ExpansionChangeView._(super.ids, this._journal)
      : revision = _journal.revision;

  final _ExpansionJournal _journal;

  /// Revision captured when this view was returned.
  final int revision;

  /// IDs touched since [previous], possibly including reverted toggles.
  /// Null means a different source, expired history or a stale current view.
  Set<String>? changesSince(ExpansionChangeView previous) {
    if (!identical(_journal, previous._journal) ||
        revision != _journal.revision) {
      return null;
    }
    return _journal.changesSince(previous.revision);
  }
}

/// One fixed-size ring, no chain of prior sets or full-set copies.
/// A bulk reset/overflow is explicitly distinguishable from an empty delta.
final class _ExpansionJournal {
  static const capacity = 512;
  final _ids = List<String?>.filled(capacity, null);
  int revision = 0;
  int _floor = 0;

  void record(String id) {
    _ids[revision % capacity] = id;
    revision++;
  }

  void invalidate() {
    revision++;
    _floor = revision;
    _ids.fillRange(0, capacity, null);
  }

  Set<String>? changesSince(int oldRevision) {
    if (oldRevision < _floor ||
        oldRevision > revision ||
        revision - oldRevision > capacity) {
      return null;
    }
    if (oldRevision == revision) return const {};
    return {
      for (var i = oldRevision; i < revision; i++) _ids[i % capacity]!,
    };
  }
}
