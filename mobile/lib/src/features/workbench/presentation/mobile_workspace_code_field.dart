import 'dart:math' as math;

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_workspace_syntax_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

typedef MobileEditorLinePosition = ({int line, double centerY});

/// Locate the visible logical line starts with binary search. Wrapped
/// continuation rows do not get extra line numbers.
List<MobileEditorLinePosition> visibleMobileEditorLines(
  MobileWorkspaceLineIndex index,
  double Function(int offset) centerForOffset, {
  required double top,
  required double bottom,
  required double halfLineHeight,
}) {
  var low = 0;
  var high = index.starts.length;
  while (low < high) {
    final mid = (low + high) ~/ 2;
    if (centerForOffset(index.starts[mid]) < top - halfLineHeight) {
      low = mid + 1;
    } else {
      high = mid;
    }
  }
  final visible = <MobileEditorLinePosition>[];
  for (var i = low; i < index.starts.length; i++) {
    final center = centerForOffset(index.starts[i]);
    if (center > bottom + halfLineHeight) break;
    visible.add((line: i + 1, centerY: center));
  }
  return visible;
}

class MobileWorkspaceCodeField extends StatefulWidget {
  const MobileWorkspaceCodeField({
    super.key,
    required this.controller,
    required this.focusNode,
    required this.readOnly,
    this.undoController,
  });

  final MobileWorkspaceSyntaxController controller;
  final FocusNode focusNode;
  final bool readOnly;
  final UndoHistoryController? undoController;

  @override
  MobileWorkspaceCodeFieldState createState() =>
      MobileWorkspaceCodeFieldState();
}

class MobileWorkspaceCodeFieldState extends State<MobileWorkspaceCodeField> {
  final _fieldRoot = GlobalKey();
  final _gutterRoot = GlobalKey();
  final _scroll = ScrollController();

  /// Reveal a logical line using the real wrapped editable layout, not an
  /// estimate based on line height. Ignore a stale selection after relayout.
  void revealSelection() {
    final selection = widget.controller.selection;
    if (!selection.isValid) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || widget.controller.selection != selection) return;
      EditableTextState? editable;
      void visit(Element element) {
        if (editable != null) return;
        if (element is StatefulElement && element.state is EditableTextState) {
          editable = element.state as EditableTextState;
          return;
        }
        element.visitChildren(visit);
      }

      final root = _fieldRoot.currentContext;
      if (root is Element) visit(root);
      final target = editable;
      if (target != null && target.mounted && target.renderEditable.hasSize) {
        target.bringIntoView(selection.extent);
      }
    });
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final root = widget.controller.themeRootStyle;
    final style =
        (Theme.of(context).textTheme.bodyMedium ??
                const TextStyle(fontSize: 14))
            .copyWith(
              fontFamily: AleraTokens.monoFontFamily,
              height: 1.35,
              color: root?.color,
            );
    final scaler = MediaQuery.textScalerOf(context);
    // Recompute width only on a controller notification; the painter itself
    // reads live RenderEditable geometry instead of estimating wrap widths.
    return DecoratedBox(
      decoration: BoxDecoration(
        color: root?.backgroundColor,
        border: Border.all(color: colors.outline),
        borderRadius: BorderRadius.circular(4),
      ),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(4),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            ListenableBuilder(
              listenable: widget.controller,
              builder: (context, _) {
                final digits = widget.controller.lineIndex.starts.length
                    .toString()
                    .length;
                final measure = TextPainter(
                  text: TextSpan(
                    text: List.filled(math.max(2, digits), '8').join(),
                    style: style,
                  ),
                  textDirection: TextDirection.ltr,
                  textScaler: scaler,
                )..layout();
                final width = measure.width + 16;
                measure.dispose();
                return SizedBox(
                  width: width,
                  child: ColoredBox(
                    color:
                        root?.backgroundColor ??
                        colors.surfaceContainerHighest.withValues(alpha: .45),
                    child: CustomPaint(
                      key: _gutterRoot,
                      painter: MobileEditorGutterPainter(
                        controller: widget.controller,
                        scroll: _scroll,
                        fieldRoot: _fieldRoot,
                        gutterRoot: _gutterRoot,
                        style: style,
                        scaler: scaler,
                        color:
                            root?.color?.withValues(alpha: .65) ??
                            colors.onSurfaceVariant,
                        activeColor: root?.color ?? colors.primary,
                      ),
                    ),
                  ),
                );
              },
            ),
            Expanded(
              child: SizedBox.expand(
                key: _fieldRoot,
                child: TextField(
                  key: const ValueKey('workspace-text-editor'),
                  controller: widget.controller,
                  focusNode: widget.focusNode,
                  undoController: widget.undoController,
                  scrollController: _scroll,
                  expands: true,
                  maxLines: null,
                  minLines: null,
                  readOnly: widget.readOnly,
                  keyboardType: TextInputType.multiline,
                  textAlignVertical: TextAlignVertical.top,
                  cursorColor: root?.color,
                  style: style,
                  decoration: InputDecoration(
                    fillColor: root?.backgroundColor,
                    border: InputBorder.none,
                    contentPadding: const EdgeInsets.all(8),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// The gutter measures the real caret rectangles provided by RenderEditable.
/// This stays in sync with wrapping, font scaling, keyboard resize and scroll.
class MobileEditorGutterPainter extends CustomPainter {
  MobileEditorGutterPainter({
    required this.controller,
    required ScrollController scroll,
    required this.fieldRoot,
    required this.gutterRoot,
    required this.style,
    required this.scaler,
    required this.color,
    required this.activeColor,
  }) : super(repaint: Listenable.merge([controller, scroll]));

  final MobileWorkspaceSyntaxController controller;
  final GlobalKey fieldRoot;
  final GlobalKey gutterRoot;
  final TextStyle style;
  final TextScaler scaler;
  final Color color;
  final Color activeColor;

  RenderEditable? _findEditable(RenderObject? root) {
    if (root == null) return null;
    if (root is RenderEditable) return root;
    RenderEditable? found;
    root.visitChildren((child) {
      found ??= _findEditable(child);
    });
    return found;
  }

  List<MobileEditorLinePosition> visibleLines(Size size) {
    final editable = _findEditable(
      fieldRoot.currentContext?.findRenderObject(),
    );
    final gutter = gutterRoot.currentContext?.findRenderObject();
    if (editable == null ||
        !editable.attached ||
        !editable.hasSize ||
        gutter is! RenderBox ||
        !gutter.attached ||
        !gutter.hasSize) {
      return const [];
    }
    final deltaY =
        editable.localToGlobal(Offset.zero).dy -
        gutter.localToGlobal(Offset.zero).dy;
    final top = math.max(0.0, deltaY);
    final bottom = math.min(size.height, deltaY + editable.size.height);
    if (bottom <= top) return const [];
    return visibleMobileEditorLines(
      controller.lineIndex,
      (offset) =>
          editable
              .getLocalRectForCaret(TextPosition(offset: offset))
              .center
              .dy +
          deltaY,
      top: top,
      bottom: bottom,
      halfLineHeight: editable.preferredLineHeight / 2,
    );
  }

  @override
  void paint(Canvas canvas, Size size) {
    final lines = visibleLines(size);
    final current =
        controller.lineIndex.lineAt(
          controller.selection.isValid ? controller.selection.extentOffset : 0,
        ) +
        1;
    canvas.save();
    canvas.clipRect(Offset.zero & size);
    for (final entry in lines) {
      final painter = TextPainter(
        text: TextSpan(
          text: entry.line.toString(),
          style: style.copyWith(
            color: entry.line == current ? activeColor : color,
          ),
        ),
        textDirection: TextDirection.ltr,
        textScaler: scaler,
        maxLines: 1,
      )..layout();
      painter.paint(
        canvas,
        Offset(
          size.width - painter.width - 8,
          entry.centerY - painter.height / 2,
        ),
      );
      painter.dispose();
    }
    canvas.restore();
  }

  @override
  bool shouldRepaint(covariant MobileEditorGutterPainter oldDelegate) => true;
}
