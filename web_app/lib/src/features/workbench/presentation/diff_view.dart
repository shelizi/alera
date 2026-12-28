import 'dart:math' as math;

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/committed_changes.dart';
import 'package:alera_web/src/features/workbench/domain/diff_options.dart';
import 'package:alera_web/src/features/workbench/domain/file_diff.dart';
import 'package:alera_web/src/features/workbench/presentation/diff_line_text.dart';
import 'package:alera_web/src/features/workbench/presentation/file_icon.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

/// Which change of a file is looked at, shared by its view and its buttons.
class DiffNavigator extends ChangeNotifier {
  int _count = 0;
  int? _selected;

  int get count => _count;
  int? get selected => _selected;

  bool canMove(int by) {
    final to = (_selected ?? (by > 0 ? -1 : _count)) + by;
    return to >= 0 && to < _count;
  }

  void move(int by) {
    if (!canMove(by)) return;
    _selected = (_selected ?? (by > 0 ? -1 : _count)) + by;
    notifyListeners();
  }

  /// More changes at the end leave the selected one where it is.
  void _show(int count, {required bool more}) {
    _count = count;
    if (!more) _selected = null;
    notifyListeners();
  }
}

/// The changes of one file.
class const _FileChanges(
  final FilePatch file,
  final FileDiff diff,

  /// The path of [file] decides these.
  final DiffColors colors,
);

/// The changes of files with line numbers and syntax colors, beside each other
/// or in one column. Only the visible lines are laid out.
class const DiffView({
  super.key,

  /// More files may be added at the end later.
  required final List<FilePatch> files,

  /// Whether each file starts with its path.
  final bool showPaths = false,
  final DiffOptions options = const DiffOptions(sideBySide: false),
  final DiffNavigator? navigator,

  /// Offers what can be done with a changed line, at a global position.
  final void Function(DiffLine line, Offset position)? onLine,
}) extends StatefulWidget {
  @override
  State<DiffView> createState() => _DiffViewState();
}

class _DiffViewState extends State<DiffView> {
  static const _rowHeight = 20.0;
  static const _barHeight = 12.0;

  /// Two columns need this much room to be of use.
  static const _sideBySideFrom = 640.0;
  static const _linesAbove = 4;

  final _firstRow = GlobalKey();
  final _across = ScrollController();
  final _files = <_FileChanges>[];
  late double _digit;
  int _digits = 2;
  double _textWidth = 0;
  bool? _sideBySide;
  List<DiffRow> _rows = const [];

  /// Which file each row belongs to.
  List<_FileChanges> _owners = const [];

  /// Whether files were only added since the rows were arranged.
  bool _grown = false;
  List<int> _changes = const [];
  Set<int> _starts = const {};

  @override
  void initState() {
    super.initState();
    _digit =
        (TextPainter(
          text: const TextSpan(text: '0000000000', style: DiffLineText.style),
          textDirection: .ltr,
        )..layout()).width /
        10;
    widget.navigator?.addListener(_moved);
    _read();
  }

  @override
  void didUpdateWidget(DiffView old) {
    super.didUpdateWidget(old);
    if (old.navigator != widget.navigator) {
      old.navigator?.removeListener(_moved);
      widget.navigator?.addListener(_moved);
    }
    final same = old.options.whitespace == widget.options.whitespace;
    if (!same || !listEquals(old.files, widget.files)) {
      _read(again: !same);
    }
  }

  @override
  void dispose() {
    widget.navigator?.removeListener(_moved);
    _across.dispose();
    _forget();
    super.dispose();
  }

  void _forget() {
    for (final file in _files) {
      file.colors.dispose();
    }
    _files.clear();
    _digits = 2;
    _textWidth = 0;
  }

  /// Reads the files that were added, or all of them when the others changed.
  void _read({bool again = false}) {
    final known = _files.length;
    final added =
        !again &&
        known > 0 &&
        widget.files.length >= known &&
        _files.indexed.every((file) => widget.files[file.$1] == file.$2.file);
    if (!added) _forget();
    _grown = added && (_grown || _sideBySide != null);
    _sideBySide = null;
    var longest = 0;
    var last = 0;
    for (final file in widget.files.skip(_files.length)) {
      final diff = FileDiff.parse(
        file.patch,
        whitespace: widget.options.whitespace,
      );
      _files.add(.new(file, diff, DiffColors(diff, file.path)));
      for (final row in diff.sideBySide.whereType<DiffPair>()) {
        for (final line in [row.left, row.right]) {
          if (line == null) continue;
          longest = math.max(longest, DiffLineText.columns(line.text));
          last = math.max(last, line.oldNumber ?? 0);
          last = math.max(last, line.newNumber ?? 0);
        }
      }
    }
    _digits = math.max(_digits, '$last'.length);
    _textWidth = math.max(_textWidth, longest * _digit + AleraTokens.space16);
  }

  Iterable<DiffRow> _rowsOf(
    _FileChanges changes, {
    required bool sideBySide,
  }) sync* {
    final _FileChanges(:file, :diff) = changes;
    if (widget.showPaths) {
      yield DiffFileStart(file.path);
      if (file.truncated) {
        yield DiffNote('Only the beginning of these changes is shown.');
      }
      if (diff.isEmpty) {
        if (diff.notes.isEmpty) yield DiffNote('No changes.');
        yield* diff.notes.map(DiffDivider.new);
      }
    }
    yield* sideBySide ? diff.sideBySide : diff.unified;
  }

  void _moved() {
    if (mounted) setState(() {});
  }

  void _arrange({required bool sideBySide}) {
    if (_sideBySide == sideBySide) return;
    _sideBySide = sideBySide;
    _rows = [];
    _owners = [];
    for (final file in _files) {
      _rows.addAll(_rowsOf(file, sideBySide: sideBySide));
      _owners.addAll(
        Iterable.generate(_rows.length - _owners.length, (_) => file),
      );
    }
    _changes = FileDiff.changesIn(_rows);
    _starts = {..._changes};
    final more = _grown;
    _grown = false;
    // The buttons beside this view are being built as well.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) widget.navigator?._show(_changes.length, more: more);
    });
  }

  int? get _target => switch (widget.navigator?.selected) {
    final selected? when selected < _changes.length => _changes[selected],
    _ => null,
  };

  void _wheel(PointerSignalEvent event) {
    if (event is! PointerScrollEvent || !_across.hasClients) return;
    final shift = HardwareKeyboard.instance.isShiftPressed;
    final by = event.scrollDelta.dx != 0
        ? event.scrollDelta.dx
        : shift
        ? event.scrollDelta.dy
        : 0.0;
    if (by == 0) return;
    final position = _across.position;
    _across.jumpTo(
      (position.pixels + by).clamp(0, position.maxScrollExtent).toDouble(),
    );
  }

  @override
  Widget build(BuildContext context) {
    if (!widget.showPaths && _files.every((file) => file.diff.isEmpty)) {
      final notes = [for (final file in _files) ...file.diff.notes];
      return AleraEmptyState(
        message: notes.isEmpty ? context.tr('No changes.') : notes.join('\n'),
      );
    }
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        if (!widget.showPaths && widget.files.any((file) => file.truncated))
          const Padding(
            padding: EdgeInsets.all(AleraTokens.space8),
            child: Tr('Only the beginning of these changes is shown.'),
          ),
        Expanded(
          child: LayoutBuilder(
            builder: (context, box) {
              _arrange(
                sideBySide:
                    widget.options.sideBySide &&
                    box.maxWidth >= _sideBySideFrom,
              );
              return _list(box.maxWidth);
            },
          ),
        ),
      ],
    );
  }

  Widget _list(double width) {
    final wrap = widget.options.wordWrap;
    final target = _target;
    final first = target == null ? 0 : math.max(0, target - _linesAbove);
    final gutter = _digits * _digit + AleraTokens.space12;
    final sideBySide = _sideBySide!;
    final numbers = sideBySide ? gutter : gutter * 2;
    final view = (sideBySide ? width / 2 : width) - numbers - _digit * 2;
    Widget sliver(int count, int Function(int index) row) {
      final delegate = SliverChildBuilderDelegate(
        (_, index) => _row(row(index), gutter, marked: row(index) == target),
        childCount: count,
      );
      return wrap
          ? SliverList(delegate: delegate)
          : SliverFixedExtentList(delegate: delegate, itemExtent: _rowHeight);
    }

    return Column(
      crossAxisAlignment: .stretch,
      children: [
        Expanded(
          child: Listener(
            onPointerSignal: wrap ? null : _wheel,
            child: SelectionArea(
              // Rows can have any height, so only a list that starts there can
              // find a change.
              child: CustomScrollView(
                key: ValueKey((target, sideBySide, wrap)),
                center: _firstRow,
                slivers: [
                  sliver(first, (index) => first - 1 - index),
                  SliverToBoxAdapter(
                    key: _firstRow,
                    child: const SizedBox.shrink(),
                  ),
                  sliver(_rows.length - first, (index) => first + index),
                ],
              ),
            ),
          ),
        ),
        if (!wrap && _textWidth > view)
          SizedBox(
            height: _barHeight,
            child: Scrollbar(
              controller: _across,
              thumbVisibility: true,
              child: SingleChildScrollView(
                controller: _across,
                scrollDirection: .horizontal,
                child: SizedBox(width: width + _textWidth - view, height: 1),
              ),
            ),
          ),
      ],
    );
  }

  Widget _band(
    String text, {
    Color color = AleraTokens.foregroundMuted,
    Widget? icon,
  }) => SelectionContainer.disabled(
    child: Container(
      height: _rowHeight,
      color: icon == null ? AleraTokens.surfaceElevated : AleraTokens.border,
      padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space12),
      child: Row(
        spacing: AleraTokens.space6,
        children: [
          ?icon,
          Expanded(
            child: Text(
              text,
              maxLines: 1,
              overflow: .ellipsis,
              style: DiffLineText.style.copyWith(color: color),
            ),
          ),
        ],
      ),
    ),
  );

  Widget _row(int index, double gutter, {required bool marked}) {
    final row = _rows[index];
    if (row is! DiffPair) {
      return switch (row) {
        DiffFileStart(:final path) => _band(
          path,
          color: AleraTokens.foreground,
          icon: FileIcon(path: path, size: AleraWebTokens.iconMd),
        ),
        DiffNote(:final text) => _band(context.tr(text)),
        DiffDivider(:final text) => _band(text),
        DiffPair() => const SizedBox.shrink(),
      };
    }
    final DiffPair(:left, :right) = row;
    final colors = _owners[index].colors;
    final wrap = widget.options.wordWrap;
    DiffCell cell(DiffLine? line, List<int?> numbers, {required bool old}) =>
        DiffCell(
          line: line,
          numbers: numbers,
          gutter: gutter,
          colors: colors,
          old: old,
          across: wrap ? null : _across,
          marked: marked,
          textWidth: _textWidth,
          starts: _starts.contains(index),
          onTap: line == null || line.kind == .context || widget.onLine == null
              ? null
              : (position) => widget.onLine!(line, position),
        );
    if (!_sideBySide!) {
      final line = (left?.kind == .removed ? left : right) ?? left!;
      return cell(line, [
        line.oldNumber,
        line.newNumber,
      ], old: line.kind == .removed);
    }
    final cells = Row(
      crossAxisAlignment: .stretch,
      children: [
        Expanded(child: cell(left, [left?.oldNumber], old: true)),
        const VerticalDivider(width: 1, color: AleraTokens.borderSubtle),
        Expanded(child: cell(right, [right?.newNumber], old: false)),
      ],
    );
    return wrap ? IntrinsicHeight(child: cells) : cells;
  }
}
