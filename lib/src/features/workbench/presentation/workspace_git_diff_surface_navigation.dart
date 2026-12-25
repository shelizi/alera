part of 'workspace_git_diff_surface.dart';

typedef _DiffNavigationTarget = ({
  int row,
  String? editablePath,
  int? editableLine,
});

/// Shared by the toolbar and the active diff viewport. Targets are actual
/// rendered-row indexes, not approximate scroll percentages; unchanged full
/// file spans can represent hundreds of thousands of rows without traversal.
final class _DiffChangeNavigator extends ChangeNotifier {
  String? _identity;
  List<_DiffNavigationTarget> _targets = const [];
  int _selected = 0;
  int? _heldSelection;
  bool _restorePlace = false;
  bool _reveal = false;
  var _closed = false;

  int get count => _targets.length;
  int get selected => _selected;
  bool get canPrevious => _selected > 0;
  bool get canNext => _selected + 1 < _targets.length;
  _DiffNavigationTarget? get target =>
      _targets.isEmpty ? null : _targets[_selected];

  /// True only while listeners are handling a request to scroll to [target].
  bool get shouldReveal => _reveal;

  void update(
    String identity,
    List<_DiffNavigationTarget> targets, {
    int? restoredSelection,
  }) {
    if (_closed) return;
    final same =
        _identity == identity &&
        _targets.length == targets.length &&
        Iterable<int>.generate(targets.length)
            .every((index) => _targets[index] == targets[index]);
    if (same) return;
    final newDiff = _identity != identity;
    _identity = identity;
    _targets = List<_DiffNavigationTarget>.unmodifiable(targets);
    if (newDiff) {
      // Null means this tab has not been shown before. Zero is a real index
      // from a previous visit and must not reveal the first difference again.
      _restorePlace = restoredSelection != null;
      _heldSelection = restoredSelection;
    }
    final maxIndex = _targets.isEmpty ? 0 : _targets.length - 1;
    if (_heldSelection != null) {
      _selected = _heldSelection!.clamp(0, maxIndex);
      if (_targets.isNotEmpty) _heldSelection = null;
    } else if (newDiff) {
      _selected = 0;
    } else {
      _selected = _selected.clamp(0, maxIndex);
    }
    // A returning tab keeps the stored scroll offset. A new visit still
    // follows the selected difference when the rendered targets change.
    _emit(reveal: !_restorePlace && _targets.isNotEmpty);
  }

  void reset() {
    if (_closed) return;
    if (_targets.isEmpty &&
        _identity == null &&
        _heldSelection == null &&
        !_restorePlace) {
      return;
    }
    _identity = null;
    _targets = const [];
    _selected = 0;
    _heldSelection = null;
    _restorePlace = false;
    _emit(reveal: false);
  }

  void navigate(int direction) {
    if (_closed || _targets.isEmpty) return;
    final next = (_selected + direction).clamp(0, _targets.length - 1);
    if (next == _selected) return;
    _selected = next;
    _restorePlace = false;
    _emit(reveal: true);
  }

  @override
  void dispose() {
    _closed = true;
    super.dispose();
  }

  void _emit({required bool reveal}) {
    _reveal = reveal;
    notifyListeners();
    _reveal = false;
  }
}

/// Scroll offset and selected difference for one diff tab layout.
///
/// The diff surface is disposed when its tab is hidden. This record lives in
/// the route [PageStorage] so the next visit can return to the same place
/// instead of jumping to the first difference.
final class _DiffViewportMemory {
  const _DiffViewportMemory({required this.offset, required this.selected});

  final double offset;
  final int selected;
}

const int _diffPlaceRestoreAttempts = 30;

String _diffViewportMemoryId(String scrollStorageKey) =>
    '$scrollStorageKey:place';

_DiffViewportMemory? _readDiffViewportMemory(
  BuildContext context,
  String scrollStorageKey,
) {
  final saved = PageStorage.maybeOf(context)
      ?.readState(context, identifier: _diffViewportMemoryId(scrollStorageKey));
  return saved is _DiffViewportMemory ? saved : null;
}

void _writeDiffViewportMemory(
  PageStorageBucket bucket,
  BuildContext context, {
  required String scrollStorageKey,
  required double offset,
  required int selected,
}) {
  bucket.writeState(
    context,
    _DiffViewportMemory(offset: offset, selected: selected),
    identifier: _diffViewportMemoryId(scrollStorageKey),
  );
}

/// True when [offset] fits in the current extent. A lazy list grows over
/// later frames, so a false result should be retried.
bool _jumpDiffScrollOffset(ScrollController controller, double offset) {
  if (!controller.hasClients || !controller.position.hasContentDimensions) {
    return false;
  }
  final position = controller.position;
  final target = offset
      .clamp(position.minScrollExtent, position.maxScrollExtent)
      .toDouble();
  if ((position.pixels - target).abs() > 0.5) controller.jumpTo(target);
  return offset <= position.maxScrollExtent + 0.5;
}

void _scheduleDiffOffsetRestore({
  required bool Function() isMounted,
  required bool Function() apply,
  required int attempt,
  required void Function(int attempt) retry,
  required VoidCallback onExhausted,
}) {
  WidgetsBinding.instance.addPostFrameCallback((_) {
    if (!isMounted()) return;
    if (apply()) return;
    if (attempt < _diffPlaceRestoreAttempts) {
      retry(attempt + 1);
      WidgetsBinding.instance.scheduleFrame();
      return;
    }
    onExhausted();
  });
}

void _revealDiffRow({
  required bool Function() isMounted,
  required AutoScrollController controller,
  required int row,
  required VoidCallback onPositioned,
}) {
  WidgetsBinding.instance.addPostFrameCallback((_) {
    if (!isMounted() || !controller.hasClients) return;
    unawaited(
      controller
          .scrollToIndex(
            row,
            preferPosition: AutoScrollPosition.begin,
            duration: const Duration(milliseconds: 80),
          )
          .whenComplete(() {
            if (isMounted()) onPositioned();
          }),
    );
  });
}

/// Loads, restores, and saves one diff viewport's place across tab switches.
final class _DiffPlaceMemory {
  _DiffPlaceMemory(this.scrollStorageKey);

  final String scrollStorageKey;
  var _loaded = false;
  var _restoreStarted = false;
  var _positioned = false;
  _DiffViewportMemory? _saved;

  /// Taken while this element is still linked. [State.deactivate] runs after
  /// the parent pointer is cleared, so a lookup from there cannot see the
  /// route [PageStorage].
  PageStorageBucket? _bucket;

  void loadOnce(BuildContext context) {
    _bucket ??= PageStorage.maybeOf(context);
    if (_loaded) return;
    _loaded = true;
    _saved = _readDiffViewportMemory(context, scrollStorageKey);
  }

  void restore(
    ScrollController controller, {
    ScrollController? linked,
    required bool Function() isMounted,
    int attempt = 0,
  }) {
    final offset = _saved?.offset;
    if (offset == null) return;
    if (attempt == 0) {
      if (_restoreStarted) return;
      _restoreStarted = true;
    }
    _scheduleDiffOffsetRestore(
      isMounted: isMounted,
      attempt: attempt,
      apply: () {
        final reached = _jumpDiffScrollOffset(controller, offset);
        if (linked != null && linked.hasClients) {
          _jumpDiffScrollOffset(linked, offset);
        }
        if (reached) _positioned = true;
        return reached;
      },
      retry: (next) => restore(
        controller,
        linked: linked,
        isMounted: isMounted,
        attempt: next,
      ),
      onExhausted: () {
        if (controller.hasClients) _positioned = true;
      },
    );
  }

  void markPositioned() => _positioned = true;

  void save(
    BuildContext context, {
    required ScrollController controller,
    required int selected,
  }) {
    final bucket = _bucket;
    if (bucket == null || !_positioned || !controller.hasClients) return;
    _writeDiffViewportMemory(
      bucket,
      context,
      scrollStorageKey: scrollStorageKey,
      offset: controller.offset,
      selected: selected,
    );
  }
}

/// Extract hunk/changed-block starts from the lazy diff row spans. We never
/// materialize unchanged full-file ranges just to find the next change.
List<_DiffNavigationTarget> _diffNavigationTargets(List<_DiffRowSpan> spans) {
  final result = <_DiffNavigationTarget>[];
  var rowOffset = 0;
  var inChange = false;

  void mark(
    int row, {
    String? editablePath,
    int? editableLine,
    bool hunk = false,
  }) {
    if (hunk || !inChange) {
      final target = (
        row: row,
        editablePath: editablePath,
        editableLine: editableLine,
      );
      if (result.isEmpty || result.last != target) result.add(target);
    }
    inChange = true;
  }

  void visitKind(GitDiffLineKind? kind, int row) {
    switch (kind) {
      case GitDiffLineKind.hunk:
        mark(row, hunk: true);
      case GitDiffLineKind.addition:
      case GitDiffLineKind.deletion:
        mark(row);
      case GitDiffLineKind.header:
      case GitDiffLineKind.context:
      case null:
        inChange = false;
    }
  }

  void visitRow(_DiffRow row, int index) {
    if (row is _DiffSyntaxScopedRow) {
      visitRow(row.row, index);
    } else if (row is _DiffLineRow) {
      visitKind(row.text.kind, index);
    } else if (row is _FullFileDiffRow) {
      visitKind(row.line.kind, index);
    } else if (row is _SideBySideDiffRow) {
      final left = row.left?.kind;
      final right = row.right?.kind;
      visitKind(
        left == GitDiffLineKind.deletion || right == GitDiffLineKind.addition
            ? GitDiffLineKind.addition
            : left ?? right,
        index,
      );
    } else if (row is _WidgetDiffRow && row.child is _EditableWorkingTreeDiff) {
      final editor = row.child as _EditableWorkingTreeDiff;
      final hunks = editor.file.lines
          .where((line) => line.kind == GitDiffLineKind.hunk)
          .toList(growable: false);
      if (hunks.isEmpty) {
        if (editor.file.lines.any(
          (line) =>
              line.kind == GitDiffLineKind.addition ||
              line.kind == GitDiffLineKind.deletion,
        )) {
          mark(index, editablePath: editor.file.path, editableLine: 0);
        }
      } else {
        for (final hunk in hunks) {
          final match = _hunkHeaderRegExp.firstMatch(hunk.text);
          final start =
              int.tryParse(match?.group(3) ?? '') ??
              int.tryParse(match?.group(1) ?? '') ??
              1;
          inChange = false;
          mark(
            index,
            editablePath: editor.file.path,
            editableLine: math.max(start - 1, 0),
            hunk: true,
          );
        }
      }
      inChange = false;
    } else {
      inChange = false;
    }
  }

  void scan(_DiffRowSpan span, int start) {
    if (span is _DiffSyntaxScopedRowSpan) {
      scan(span.span, start);
    } else if (span is _FullFileContextDiffRowSpan ||
        span is _FullFileSideBySideContextDiffRowSpan) {
      inChange = false;
    } else if (span is _FullFileForcedDiffRowSpan ||
        span is _FullFileSideBySideForcedDiffRowSpan) {
      if (span.length > 0) mark(start);
    } else if (span is _DiffLineRowSpan) {
      for (var i = 0; i < span.lines.length; i++) {
        visitKind(span.lines[i].kind, start + i);
      }
    } else if (span is _ProjectedSideBySideDiffRowSpan) {
      final file = span.file;
      for (var i = 0; i < file.sideBySideRows.length; i++) {
        final projected = file.sideBySideRows[i];
        if (projected.kind == GitDiffSideBySideRowKind.passthrough) {
          final index = projected.lineIndex;
          visitKind(index == null ? null : file.lines[index].kind, start + i);
        } else {
          final oldIndex = projected.leftLineIndex;
          final newIndex = projected.rightLineIndex;
          final left = oldIndex == null ? null : file.lines[oldIndex].kind;
          final right = newIndex == null ? null : file.lines[newIndex].kind;
          visitKind(
            left == GitDiffLineKind.deletion ||
                    right == GitDiffLineKind.addition
                ? GitDiffLineKind.addition
                : left ?? right,
            start + i,
          );
        }
      }
    } else if (span is _MaterializedDiffRowSpan) {
      for (var i = 0; i < span.rows.length; i++) {
        visitRow(span.rows[i], start + i);
      }
    } else {
      // Future span types should supply a specialized lazy case above.
      inChange = false;
    }
  }

  for (final span in spans) {
    scan(span, rowOffset);
    rowOffset += span.length;
  }
  return result;
}
