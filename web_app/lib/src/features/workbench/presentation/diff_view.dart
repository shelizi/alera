import 'dart:math' as math;

import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/features/workbench/domain/diff_options.dart';
import 'package:alera_web/src/features/workbench/domain/file_diff.dart';
import 'package:alera_web/src/features/workbench/presentation/diff_line_text.dart';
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

  void _reset(int count) {
    _count = count;
    _selected = null;
    notifyListeners();
  }
}

/// The changes of one file with line numbers and syntax colors, beside each
/// other or in one column. Only the visible lines are laid out.
class const DiffView({
  super.key,
  required final String patch,
  required final bool truncated,

  /// Decides the syntax colors.
  required final String path,
  final DiffOptions options = const DiffOptions(sideBySide: false),
  final DiffNavigator? navigator,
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
  late FileDiff _diff;
  late DiffColors _colors;
  late double _digit;
  int _digits = 2;
  double _textWidth = 0;
  bool? _sideBySide;
  List<DiffRow> _rows = const [];
  List<int> _changes = const [];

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
    _parse();
  }

  @override
  void didUpdateWidget(DiffView old) {
    super.didUpdateWidget(old);
    if (old.navigator != widget.navigator) {
      old.navigator?.removeListener(_moved);
      widget.navigator?.addListener(_moved);
    }
    if (old.patch != widget.patch ||
        old.path != widget.path ||
        old.options.whitespace != widget.options.whitespace) {
      _colors.dispose();
      _parse();
    }
  }

  @override
  void dispose() {
    widget.navigator?.removeListener(_moved);
    _across.dispose();
    _colors.dispose();
    super.dispose();
  }

  void _parse() {
    _diff = FileDiff.parse(widget.patch, whitespace: widget.options.whitespace);
    _colors = DiffColors(_diff, widget.path);
    _sideBySide = null;
    var longest = 0;
    var last = 0;
    for (final row in _diff.sideBySide.whereType<DiffPair>()) {
      for (final line in [row.left, row.right]) {
        if (line == null) continue;
        longest = math.max(longest, DiffLineText.columns(line.text));
        last = math.max(last, line.oldNumber ?? 0);
        last = math.max(last, line.newNumber ?? 0);
      }
    }
    _digits = math.max(2, '$last'.length);
    _textWidth = longest * _digit + AleraTokens.space16;
  }

  void _moved() {
    if (mounted) setState(() {});
  }

  void _arrange({required bool sideBySide}) {
    if (_sideBySide == sideBySide) return;
    _sideBySide = sideBySide;
    _rows = sideBySide ? _diff.sideBySide : _diff.unified;
    _changes = FileDiff.changesIn(_rows);
    // The buttons beside this view are being built as well.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) widget.navigator?._reset(_changes.length);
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
    if (_diff.isEmpty) {
      return AleraEmptyState(
        message: _diff.notes.isEmpty
            ? context.tr('No changes.')
            : _diff.notes.join('\n'),
      );
    }
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        if (widget.truncated)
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
        (_, index) =>
            _row(_rows[row(index)], gutter, marked: row(index) == target),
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

  Widget _row(DiffRow row, double gutter, {required bool marked}) {
    if (row is DiffDivider) {
      return SelectionContainer.disabled(
        child: Container(
          height: _rowHeight,
          color: AleraTokens.surfaceElevated,
          padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space12),
          alignment: .centerLeft,
          child: Text(
            row.text,
            maxLines: 1,
            overflow: .ellipsis,
            style: DiffLineText.style.copyWith(
              color: AleraTokens.foregroundMuted,
            ),
          ),
        ),
      );
    }
    final DiffPair(:left, :right) = row as DiffPair;
    final wrap = widget.options.wordWrap;
    DiffCell cell(DiffLine? line, List<int?> numbers, {required bool old}) =>
        DiffCell(
          line: line,
          numbers: numbers,
          gutter: gutter,
          colors: _colors,
          old: old,
          across: wrap ? null : _across,
          marked: marked,
          textWidth: _textWidth,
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
