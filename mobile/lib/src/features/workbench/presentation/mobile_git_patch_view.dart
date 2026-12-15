import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:math' as math;

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_layout_cache.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_edit_target.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_lines.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_patch_rows.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_git_read_cache.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

/// Shared bounded Git patch viewer. Search and layout operate entirely on
/// the received patch, and the original patch is available for exact copying.
class MobileGitPatchView extends StatefulWidget {
  const MobileGitPatchView({
    super.key,
    required this.patch,
    required this.truncated,
    this.snapshot,
    this.initialViewport,
    this.onViewportChanged,
    this.revalidating = false,
    this.fullContext = false,
    this.referenceOnly = false,
    this.onEditWorkingFile,
    this.onRestoreWorkingChange,
    this.onStageWorkingChange,
    this.stageWorkingChange = true,
    this.editingWorkingFile = false,
    this.showWorkingFileProgress = true,
    this.emptyMessage = 'No printable patch for this file.',
  });

  final String patch;
  final bool truncated;
  final MobileWorkspaceFileDiff? snapshot;
  final MobileGitPatchViewport? initialViewport;
  final ValueChanged<MobileGitPatchViewport>? onViewportChanged;
  final bool revalidating;
  final bool fullContext;
  final bool referenceOnly;
  final ValueChanged<MobileGitPatchEditTarget?>? onEditWorkingFile;
  final void Function(MobileGitPatchLine anchor, bool singleLine)?
  onRestoreWorkingChange;
  final void Function(MobileGitPatchLine anchor, bool singleLine)?
  onStageWorkingChange;
  final bool stageWorkingChange;
  final bool editingWorkingFile;
  final bool showWorkingFileProgress;
  final String emptyMessage;

  @override
  State<MobileGitPatchView> createState() => _MobileGitPatchViewState();
}

class _MobileGitPatchViewState extends State<MobileGitPatchView> {
  static const _previewLimit = MobileGitPatchLayouts.previewLimit;
  final _vertical = ScrollController();
  final _horizontal = ScrollController();
  final _query = TextEditingController();
  final _splitOffset = ValueNotifier<double>(0);
  MobileGitPatchMode _mode = .unified;
  bool _changesOnly = false;
  late MobileGitPatchLayouts _layouts;
  List<MobileGitPatchLine> get _lines => _layouts.lines;
  late List<MobileGitPatchRow> _rows;
  List<int> _changeRows = const [];
  int _changeIndex = 0;
  late MobileGitPatchSearch _search;
  Map<(int, int), List<MobileGitPatchHit>> _hitsByCell = {};
  int _current = 0;
  int _maxChars = 0;
  double _rowHeight = 26;
  double _splitContentWidth = 0;
  double _splitMaxOffset = 0;
  double _splitViewport = 0;
  bool _restoringViewport = false;
  double _lastRowOffset = 0;
  double _lastHorizontalOffset = 0;

  @override
  void initState() {
    super.initState();
    final saved = widget.initialViewport;
    if (saved != null) {
      _mode = saved.mode;
      _changesOnly = saved.changesOnly;
      _query.text = saved.query;
      _lastRowOffset = saved.rowOffset;
      _lastHorizontalOffset = saved.horizontalOffset;
      _restoringViewport = true;
    }
    _loadPatch();
    if (saved != null) {
      _changeIndex = _changeAtRow(saved.rowOffset.floor());
    }
    _vertical.addListener(_rememberViewport);
    _horizontal.addListener(_rememberViewport);
    _splitOffset.addListener(_rememberViewport);
    if (saved != null) {
      if (_search.hits.isNotEmpty) {
        _current = saved.match.clamp(0, _search.hits.length - 1);
      }
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        if (_vertical.hasClients) {
          _vertical.jumpTo(
            (saved.rowOffset * _rowHeight).clamp(
              0.0,
              _vertical.position.maxScrollExtent,
            ),
          );
        }
        if (_horizontal.hasClients) {
          _horizontal.jumpTo(
            saved.horizontalOffset.clamp(
              0.0,
              _horizontal.position.maxScrollExtent,
            ),
          );
        }
        if (_mode == .split) {
          _splitOffset.value = saved.splitOffset.clamp(0.0, _splitMaxOffset);
        }
        _restoringViewport = false;
        _rememberViewport();
      });
    }
  }

  void _rememberViewport() {
    final save = widget.onViewportChanged;
    if (save == null || _restoringViewport || !mounted) return;
    if (_vertical.hasClients) {
      _lastRowOffset = math.max(0.0, _vertical.offset / _rowHeight);
    }
    if (_horizontal.hasClients) {
      _lastHorizontalOffset = math.max(0.0, _horizontal.offset);
    }
    save((
      mode: _mode,
      changesOnly: _changesOnly,
      query: _query.text,
      match: _current,
      rowOffset: _lastRowOffset,
      horizontalOffset: _lastHorizontalOffset,
      splitOffset: _splitOffset.value,
    ));
  }

  @override
  void didUpdateWidget(covariant MobileGitPatchView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.patch != widget.patch) {
      final previous = oldWidget.snapshot;
      final current = widget.snapshot;
      final sameScope =
          previous != null &&
          current != null &&
          previous.relativePath == current.relativePath &&
          previous.area == current.area &&
          previous.fullContext == current.fullContext;
      final offset = _vertical.hasClients ? _vertical.offset : 0.0;
      final horizontal = _horizontal.hasClients ? _horizontal.offset : 0.0;
      final oldHit = _activeHit;
      _loadPatch();
      if (sameScope && _query.text.isEmpty) {
        _changeIndex = _changeAtRow((offset / _rowHeight).floor());
        // Preserve the visible row offset on a same-file refresh, clamped
        // after layout if the updated patch is shorter.
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (!mounted) return;
          if (_vertical.hasClients) {
            _vertical.jumpTo(
              offset.clamp(0.0, _vertical.position.maxScrollExtent),
            );
          }
          if (_horizontal.hasClients) {
            _horizontal.jumpTo(
              horizontal.clamp(0.0, _horizontal.position.maxScrollExtent),
            );
          }
          if (_mode == .split) {
            _splitOffset.value = _splitOffset.value.clamp(0.0, _splitMaxOffset);
          }
        });
      } else {
        if (sameScope && oldHit != null && _search.hits.isNotEmpty) {
          // Keep the closest occurrence to the previously selected match.
          var nearest = 0;
          for (var i = 1; i < _search.hits.length; i++) {
            if ((_search.hits[i].row - oldHit.row).abs() <
                (_search.hits[nearest].row - oldHit.row).abs()) {
              nearest = i;
            }
          }
          _current = nearest;
        }
        _scheduleJump();
      }
    }
  }

  void _loadPatch() {
    _layouts = MobileGitPatchLayouts.forPatch(
      widget.patch,
      snapshot: widget.snapshot,
    );
    _rebuildRows();
  }

  void _rebuildRows() {
    final layout = _layouts.layout(mode: _mode, changesOnly: _changesOnly);
    _rows = layout.rows;
    _changeRows = layout.changeRows;
    _changeIndex = _changeRows.isEmpty
        ? 0
        : _changeIndex.clamp(0, _changeRows.length - 1);
    _maxChars = layout.maxChars;
    _rebuildSearch();
  }

  void _rebuildSearch() {
    _search = searchMobileGitPatch(_rows, _query.text);
    _current = 0;
    _hitsByCell = {};
    for (final hit in _search.hits) {
      (_hitsByCell[(hit.row, hit.side)] ??= []).add(hit);
    }
  }

  void _changeMode(MobileGitPatchMode mode) {
    if (_mode == mode) return;
    setState(() {
      _mode = mode;
      _rebuildRows();
    });
    _rememberViewport();
    _scheduleLayoutJump();
  }

  void _changeFilter(bool selected) {
    setState(() {
      _changesOnly = selected;
      _rebuildRows();
    });
    _rememberViewport();
    _scheduleLayoutJump();
  }

  int _changeAtRow(int row) {
    if (_changeRows.isEmpty) return 0;
    var low = 0;
    var high = _changeRows.length;
    while (low < high) {
      final middle = (low + high) ~/ 2;
      if (_changeRows[middle] <= row) {
        low = middle + 1;
      } else {
        high = middle;
      }
    }
    return math.max(0, low - 1);
  }

  void _scheduleLayoutJump() {
    if (_query.text.isNotEmpty || _changeRows.isEmpty) {
      _scheduleJump();
    } else {
      _jumpToChange(_changeIndex);
    }
  }

  void _jumpToChange(int index) {
    if (index < 0 || index >= _changeRows.length) return;
    setState(() => _changeIndex = index);
    final rows = _changeRows;
    final row = rows[index];
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted ||
          !identical(rows, _changeRows) ||
          _changeIndex != index ||
          !_vertical.hasClients) {
        return;
      }
      _vertical.jumpTo(
        (row * _rowHeight).clamp(0.0, _vertical.position.maxScrollExtent),
      );
      _rememberViewport();
    });
  }

  Future<void> _chooseChange() async {
    final rows = _changeRows;
    final projection = _rows;
    final selected = _changeIndex;
    final choice = await showModalBottomSheet<int>(
      context: context,
      useSafeArea: true,
      builder: (context) => Column(
        children: [
          Padding(
            padding: AleraTokens.contentPadding,
            child: MobileText(
              'Go to change',
              style: Theme.of(context).textTheme.titleMedium,
            ),
          ),
          Expanded(
            child: ListView.builder(
              itemCount: rows.length,
              itemBuilder: (context, index) {
                final row = projection[rows[index]];
                final old = row.left?.oldLineNumber;
                final next =
                    row.right?.newLineNumber ?? row.left?.newLineNumber;
                final line = row.left ?? row.right!;
                final location = [
                  if (old != null) 'Before $old',
                  if (next != null) 'After $next',
                ].join(' / ');
                return ListTile(
                  selected: index == selected,
                  title: MobileText(
                    location.isEmpty
                        ? 'Change {index}'
                        : 'Change {index} · {location}',
                    values: {'index': index + 1, 'location': location},
                  ),
                  subtitle: Text(
                    line.text,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                  onTap: () => Navigator.of(context).pop(index),
                );
              },
            ),
          ),
        ],
      ),
    );
    if (mounted && identical(rows, _changeRows) && choice != null) {
      _jumpToChange(choice);
    }
  }

  MobileGitPatchHit? get _activeHit =>
      _search.hits.isEmpty ? null : _search.hits[_current];

  MobileGitPatchLine? get _restoreAnchor {
    if (_changeRows.isEmpty) return null;
    final row = _rows[_changeRows[_changeIndex]];
    for (final line in [row.left, row.right]) {
      if (line != null &&
          ((line.kind == .removed && line.oldLineNumber != null) ||
              (line.kind == .added && line.newLineNumber != null))) {
        return line;
      }
    }
    return null;
  }

  MobileGitPatchEditTarget? _editTarget() {
    MobileGitPatchEditTarget? target(MobileGitPatchLine? line) {
      if (line == null ||
          line.newLineNumber == null ||
          line.text.isEmpty ||
          (line.kind != .added && line.kind != .context)) {
        return null;
      }
      return (line: line.newLineNumber!, evidence: line.text.substring(1));
    }

    final hit = _activeHit;
    if (hit != null) {
      final row = _rows[hit.row];
      final found = target(hit.side == 0 ? row.left : row.right);
      if (found != null) return found;
    }
    if (_changeRows.isEmpty) return null;
    final first = _changeRows[_changeIndex];
    final end = _changeIndex + 1 < _changeRows.length
        ? _changeRows[_changeIndex + 1]
        : _rows.length;
    for (var index = first; index < end; index++) {
      final row = _rows[index];
      if (row.left?.text == r'\ No newline at end of file') continue;
      if (row.left?.kind == .hunk ||
          row.left?.kind == .header ||
          row.left?.kind == .context) {
        break;
      }
      final found = target(row.right) ?? target(row.left);
      if (found != null) return found;
    }
    // A deletion-only change has no new-side line. Open the file without
    // inventing a coordinate on the remaining working text.
    return null;
  }

  void _scheduleJump() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final hit = _activeHit;
      if (hit != null) {
        final index = _changeAtRow(hit.row);
        if (_changeIndex != index) setState(() => _changeIndex = index);
      }
      if (_vertical.hasClients) {
        final offset = (hit?.row ?? 0) * _rowHeight;
        _vertical.jumpTo(offset.clamp(0.0, _vertical.position.maxScrollExtent));
      }
      var prefixWidth = 0.0;
      if (hit != null) {
        final row = _rows[hit.row];
        final line = hit.side == 0 ? row.left! : row.right!;
        var end = math.min(hit.start, _previewLimit);
        if (end < line.text.length &&
            end > 0 &&
            line.text.codeUnitAt(end - 1) >= 0xd800 &&
            line.text.codeUnitAt(end - 1) <= 0xdbff) {
          end--;
        }
        final prefix = TextPainter(
          text: TextSpan(
            text: line.text.substring(0, end),
            style: _mono(context),
          ),
          textDirection: Directionality.of(context),
          textScaler: MediaQuery.textScalerOf(context),
          maxLines: 1,
        )..layout();
        prefixWidth = prefix.width;
        prefix.dispose();
      }
      if (_mode == .split) {
        final offset = prefixWidth > _splitViewport - 32 ? prefixWidth : 0.0;
        _splitOffset.value = offset.clamp(0.0, _splitMaxOffset);
      } else if (_horizontal.hasClients) {
        final target = 104 + prefixWidth;
        final offset = target > _horizontal.position.viewportDimension - 64
            ? target - 56
            : 0.0;
        _horizontal.jumpTo(
          offset.clamp(0.0, _horizontal.position.maxScrollExtent),
        );
      }
    });
  }

  void _moveHit(int step) {
    if (_search.hits.isEmpty) return;
    setState(() => _current = (_current + step) % _search.hits.length);
    _rememberViewport();
    _scheduleJump();
  }

  @override
  void dispose() {
    _vertical.dispose();
    _horizontal.dispose();
    _query.dispose();
    _splitOffset.dispose();
    super.dispose();
  }

  Color? _lineColor(ColorScheme colors, MobileGitPatchLine line) =>
      switch (line.kind) {
        .added => colors.tertiary.withValues(alpha: 0.16),
        .removed => colors.error.withValues(alpha: 0.15),
        .hunk => colors.primary.withValues(alpha: 0.12),
        _ => null,
      };

  TextSpan _span(
    BuildContext context,
    MobileGitPatchLine line,
    List<MobileGitPatchHit> hits, {
    required bool preview,
  }) {
    final colors = Theme.of(context).colorScheme;
    final base = TextStyle(
      fontWeight: line.kind == .header || line.kind == .hunk
          ? FontWeight.w600
          : FontWeight.normal,
    );
    var end = preview
        ? math.min(_previewLimit, line.text.length)
        : line.text.length;
    // Never truncate between surrogate code units.
    if (end < line.text.length &&
        end > 0 &&
        line.text.codeUnitAt(end - 1) >= 0xd800 &&
        line.text.codeUnitAt(end - 1) <= 0xdbff) {
      end--;
    }
    final bounds = <int>{0, end};
    final changedRanges = line.changedRanges;
    for (final range in changedRanges) {
      if (range.start >= end) break;
      bounds.add(range.start);
      bounds.add(math.min(range.end, end));
    }
    for (final hit in hits) {
      if (hit.start >= end) break;
      bounds.add(hit.start);
      bounds.add(math.min(hit.end, end));
    }
    final points = bounds.toList()..sort();
    final children = <TextSpan>[];
    var hitIndex = 0;
    var changeIndex = 0;
    for (var i = 0; i + 1 < points.length; i++) {
      final from = points[i];
      final to = points[i + 1];
      while (hitIndex < hits.length && hits[hitIndex].end <= from) {
        hitIndex++;
      }
      final match =
          hitIndex < hits.length &&
              hits[hitIndex].start <= from &&
              hits[hitIndex].end >= to
          ? hits[hitIndex]
          : null;
      while (changeIndex < changedRanges.length &&
          changedRanges[changeIndex].end <= from) {
        changeIndex++;
      }
      final changed =
          changeIndex < changedRanges.length &&
          from >= changedRanges[changeIndex].start &&
          to <= changedRanges[changeIndex].end;
      final active = identical(match, _activeHit) && match != null;
      final changeColor = line.kind == .added ? colors.tertiary : colors.error;
      children.add(
        TextSpan(
          text: line.text.substring(from, to),
          style: match != null
              ? TextStyle(
                  backgroundColor: active
                      ? colors.primary
                      : AleraTokens.warning,
                  color: active ? colors.onPrimary : Colors.black,
                  fontWeight: FontWeight.w700,
                )
              : changed
              ? TextStyle(
                  backgroundColor: changeColor.withValues(alpha: 0.34),
                  fontWeight: FontWeight.w700,
                )
              : null,
        ),
      );
    }
    if (end < line.text.length) {
      children.add(const TextSpan(text: ' … [full line]'));
    }
    return TextSpan(style: base, children: children);
  }

  TextStyle _mono(BuildContext context) =>
      (Theme.of(context).textTheme.bodySmall ?? const TextStyle(fontSize: 12))
          .copyWith(fontFamily: AleraTokens.monoFontFamily);

  Future<void> _showLine(
    MobileGitPatchLine line,
    List<MobileGitPatchHit> hits,
  ) async {
    await showDialog<void>(
      context: context,
      builder: (context) => AlertDialog(
        title: const MobileText('Full patch line'),
        content: SingleChildScrollView(
          child: SelectableText.rich(
            _span(context, line, hits, preview: false),
            style: _mono(context),
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(context).pop(),
            child: const MobileText('Close'),
          ),
        ],
      ),
    );
  }

  Widget _cell(
    BuildContext context,
    MobileGitPatchLine? line,
    int row,
    int side, {
    required bool bothNumbers,
    int? hitSide,
  }) {
    if (line == null) return const SizedBox.expand();
    final colors = Theme.of(context).colorScheme;
    final hits =
        _hitsByCell[(row, hitSide ?? side)] ?? const <MobileGitPatchHit>[];
    Widget number(int? number) => SizedBox(
      width: 48,
      child: Text(
        number?.toString() ?? '',
        textAlign: .right,
        style: _mono(context).copyWith(color: colors.onSurfaceVariant),
        maxLines: 1,
      ),
    );
    return ColoredBox(
      color: _lineColor(colors, line) ?? Colors.transparent,
      child: Row(
        children: [
          if (bothNumbers || side == 0) number(line.oldLineNumber),
          if (bothNumbers || side == 1) number(line.newLineNumber),
          const SizedBox(width: AleraTokens.space8),
          Expanded(
            child: _mode == .split
                ? ValueListenableBuilder<double>(
                    valueListenable: _splitOffset,
                    child: Text.rich(
                      _span(context, line, hits, preview: true),
                      style: _mono(context),
                      maxLines: 1,
                      softWrap: false,
                      overflow: .clip,
                    ),
                    builder: (context, offset, child) => ClipRect(
                      child: OverflowBox(
                        alignment: Alignment.centerLeft,
                        minWidth: _splitContentWidth,
                        maxWidth: _splitContentWidth,
                        child: Transform.translate(
                          offset: Offset(-math.min(offset, _splitMaxOffset), 0),
                          child: child,
                        ),
                      ),
                    ),
                  )
                : Text.rich(
                    _span(context, line, hits, preview: true),
                    style: _mono(context),
                    maxLines: 1,
                    softWrap: false,
                    overflow: .clip,
                  ),
          ),
          if (line.text.length > _previewLimit)
            IconButton(
              tooltip: mobileText(context, 'View full line'),
              onPressed: () => _showLine(line, hits),
              icon: const Icon(Icons.open_in_full, size: 14),
              padding: EdgeInsets.zero,
              constraints: const BoxConstraints.tightFor(width: 28, height: 24),
            ),
          const SizedBox(width: AleraTokens.space8),
        ],
      ),
    );
  }

  Widget _row(BuildContext context, int index) {
    final row = _rows[index];
    if (row.spanning) {
      return _cell(context, row.left, index, 0, bothNumbers: true);
    }
    return Row(
      children: [
        Expanded(child: _cell(context, row.left, index, 0, bothNumbers: false)),
        VerticalDivider(
          width: 1,
          thickness: 1,
          color: Theme.of(context).dividerColor,
        ),
        Expanded(
          child: _cell(
            context,
            row.right,
            index,
            1,
            bothNumbers: false,
            hitSide: identical(row.left, row.right) ? 0 : 1,
          ),
        ),
      ],
    );
  }

  Widget _patchList(BuildContext context, BoxConstraints constraints) {
    final scale = MediaQuery.textScalerOf(context).scale(12) / 12;
    _rowHeight = math.max(26.0, 22 * scale);
    final lineWidth = 120 + _maxChars * 12.0 * scale;
    final list = NotificationListener<ScrollUpdateNotification>(
      onNotification: (notification) {
        if (notification.metrics.axis == Axis.vertical &&
            notification.dragDetails != null) {
          final index = _changeAtRow(
            (notification.metrics.pixels / _rowHeight).floor(),
          );
          if (index != _changeIndex) setState(() => _changeIndex = index);
        }
        return false;
      },
      child: SelectionArea(
        child: ListView.builder(
          controller: _vertical,
          itemExtent: _rowHeight,
          itemCount: _rows.length,
          itemBuilder: _row,
        ),
      ),
    );
    if (_mode == .split) {
      // Both panes stay visible even on a narrow phone. Scroll their source
      // text together while preserving the line numbers and vertical pairing.
      _splitViewport = math.max(1.0, (constraints.maxWidth - 1) / 2 - 92);
      _splitContentWidth = math.max(_splitViewport, lineWidth);
      _splitMaxOffset = math.max(0.0, _splitContentWidth - _splitViewport);
      return Column(
        children: [
          Row(
            children: [
              Expanded(
                child: Center(
                  child: MobileText('Before', style: _mono(context)),
                ),
              ),
              Expanded(
                child: Center(
                  child: MobileText('After', style: _mono(context)),
                ),
              ),
            ],
          ),
          Expanded(child: list),
          if (_splitMaxOffset > 0)
            ValueListenableBuilder<double>(
              valueListenable: _splitOffset,
              builder: (context, offset, _) => Slider(
                min: 0,
                max: _splitMaxOffset,
                value: offset.clamp(0.0, _splitMaxOffset),
                onChanged: (value) => _splitOffset.value = value,
                semanticFormatterCallback: (value) =>
                    'Horizontal position ${(value / _splitMaxOffset * 100).round()} percent',
              ),
            ),
        ],
      );
    }
    return Scrollbar(
      controller: _horizontal,
      thumbVisibility: true,
      notificationPredicate: (notification) =>
          notification.metrics.axis == Axis.horizontal,
      child: SingleChildScrollView(
        controller: _horizontal,
        scrollDirection: Axis.horizontal,
        child: SizedBox(
          width: math.max(constraints.maxWidth, lineWidth),
          child: list,
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    if (widget.patch.isEmpty) {
      return Center(
        child: MobileText(
          widget.fullContext
              ? 'No textual changes to display as a full-file diff.'
              : widget.emptyMessage,
        ),
      );
    }
    final hit = _activeHit;
    final restoreAnchor = _restoreAnchor;
    return Column(
      children: [
        if (widget.fullContext && !widget.referenceOnly)
          Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space8,
              vertical: AleraTokens.space4,
            ),
            child: MobileText(
              widget.truncated
                  ? 'Full-file context requested · incomplete patch'
                  : _lines.any((line) => line.kind == .hunk)
                  ? 'Full-file context'
                  : 'No textual hunks · full file unavailable',
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
        if (widget.truncated)
          const Padding(
            padding: AleraTokens.contentPadding,
            child: MobileText('Patch truncated at 512 KiB.'),
          ),
        if (!widget.referenceOnly)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
            child: Wrap(
              spacing: AleraTokens.space4,
              runSpacing: 0,
              crossAxisAlignment: .center,
              children: [
                ChoiceChip(
                  label: const MobileText('Unified'),
                  selected: _mode == .unified,
                  onSelected: (_) => _changeMode(.unified),
                ),
                ChoiceChip(
                  label: const MobileText('Side by side'),
                  selected: _mode == .split,
                  onSelected: (_) => _changeMode(.split),
                ),
                FilterChip(
                  label: const MobileText('Changes only'),
                  selected: _changesOnly,
                  onSelected: _changeFilter,
                ),
                IconButton(
                  tooltip: mobileText(context, 'Copy patch'),
                  onPressed: widget.revalidating
                      ? null
                      : () async {
                          await Clipboard.setData(
                            ClipboardData(text: widget.patch),
                          );
                          if (context.mounted) {
                            ScaffoldMessenger.of(context).showSnackBar(
                              const SnackBar(
                                content: MobileText('Patch copied'),
                              ),
                            );
                          }
                        },
                  icon: const Icon(Icons.copy_outlined),
                ),
                if (widget.onEditWorkingFile != null)
                  IconButton(
                    tooltip: mobileText(context, 'Edit working file'),
                    onPressed:
                        widget.revalidating ||
                            widget.truncated ||
                            widget.editingWorkingFile
                        ? null
                        : () => widget.onEditWorkingFile!(_editTarget()),
                    icon:
                        widget.editingWorkingFile &&
                            widget.showWorkingFileProgress
                        ? const SizedBox.square(
                            dimension: 18,
                            child: CircularProgressIndicator(strokeWidth: 2),
                          )
                        : const Icon(Icons.edit_outlined),
                  ),
                if (widget.onStageWorkingChange != null &&
                    restoreAnchor != null)
                  PopupMenuButton<bool>(
                    tooltip: mobileText(
                      context,
                      widget.stageWorkingChange
                          ? 'Stage selected change'
                          : 'Unstage selected change',
                    ),
                    icon: Icon(
                      widget.stageWorkingChange
                          ? Icons.add_circle_outline
                          : Icons.remove_circle_outline,
                    ),
                    enabled:
                        !widget.revalidating &&
                        !widget.truncated &&
                        !widget.editingWorkingFile,
                    onSelected: (singleLine) => widget.onStageWorkingChange
                        ?.call(restoreAnchor, singleLine),
                    itemBuilder: (_) => [
                      PopupMenuItem(
                        value: false,
                        child: MobileText(
                          widget.stageWorkingChange
                              ? 'Stage change block'
                              : 'Unstage change block',
                        ),
                      ),
                      PopupMenuItem(
                        value: true,
                        child: MobileText(
                          widget.stageWorkingChange
                              ? 'Stage one line…'
                              : 'Unstage one line…',
                        ),
                      ),
                    ],
                  ),
                if (widget.onRestoreWorkingChange != null &&
                    restoreAnchor != null)
                  PopupMenuButton<bool>(
                    tooltip: mobileText(context, 'Restore selected change'),
                    icon: const Icon(Icons.undo_outlined),
                    enabled:
                        !widget.revalidating &&
                        !widget.truncated &&
                        !widget.editingWorkingFile,
                    onSelected: (singleLine) => widget.onRestoreWorkingChange
                        ?.call(restoreAnchor, singleLine),
                    itemBuilder: (_) => const [
                      PopupMenuItem(
                        value: false,
                        child: MobileText('Restore change block'),
                      ),
                      PopupMenuItem(
                        value: true,
                        child: MobileText('Restore one line…'),
                      ),
                    ],
                  ),
                if (_changeRows.isNotEmpty) ...[
                  IconButton(
                    tooltip: mobileText(context, 'Previous change'),
                    onPressed: _changeIndex == 0
                        ? null
                        : () => _jumpToChange(_changeIndex - 1),
                    icon: const Icon(Icons.arrow_upward, size: 18),
                    visualDensity: VisualDensity.compact,
                  ),
                  TextButton(
                    onPressed: _chooseChange,
                    child: Text(
                      mobileText(context, 'Change {index}/{total}', {
                        'index': _changeIndex + 1,
                        'total': _changeRows.length,
                      }),
                    ),
                  ),
                  IconButton(
                    tooltip: mobileText(context, 'Next change'),
                    onPressed: _changeIndex + 1 == _changeRows.length
                        ? null
                        : () => _jumpToChange(_changeIndex + 1),
                    icon: const Icon(Icons.arrow_downward, size: 18),
                    visualDensity: VisualDensity.compact,
                  ),
                ],
              ],
            ),
          ),
        if (!widget.referenceOnly)
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
            child: Row(
              children: [
                Expanded(
                  child: AleraSearchField(
                    controller: _query,
                    dense: true,
                    hintText: mobileText(context, 'Find in patch'),
                    onChanged: (_) {
                      setState(_rebuildSearch);
                      _rememberViewport();
                      _scheduleJump();
                    },
                  ),
                ),
                if (_query.text.isNotEmpty)
                  Text(
                    '${hit == null ? 0 : _current + 1}/${_search.hits.length}${_search.capped ? '+' : ''}',
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                IconButton(
                  tooltip: mobileText(context, 'Previous match'),
                  onPressed: hit == null ? null : () => _moveHit(-1),
                  icon: const Icon(Icons.keyboard_arrow_up),
                ),
                IconButton(
                  tooltip: mobileText(context, 'Next match'),
                  onPressed: hit == null ? null : () => _moveHit(1),
                  icon: const Icon(Icons.keyboard_arrow_down),
                ),
                if (hit != null)
                  IconButton(
                    tooltip: mobileText(context, 'View selected match'),
                    onPressed: () {
                      final row = _rows[hit.row];
                      final line = hit.side == 0 ? row.left! : row.right!;
                      _showLine(line, _hitsByCell[(hit.row, hit.side)]!);
                    },
                    icon: const Icon(Icons.open_in_full),
                  ),
              ],
            ),
          ),
        if (_rows.isEmpty)
          const Expanded(child: Center(child: MobileText('No visible changes')))
        else
          Expanded(child: LayoutBuilder(builder: _patchList)),
      ],
    );
  }
}
