import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';

import 'management_colors.dart';

/// Text that is marked across everything in [child], with what is marked at
/// hand for a menu.
class ManagementSelection extends StatefulWidget {
  const ManagementSelection({
    super.key,
    this.mouseOnly = false,
    required this.child,
  });

  /// Where a finger replies with a swipe and opens a menu with a long press.
  /// Marking wants both gestures too, so it is only there beside a mouse.
  final bool mouseOnly;
  final Widget child;

  @override
  State<ManagementSelection> createState() => ManagementSelectionState();
}

class ManagementSelectionState extends State<ManagementSelection> {
  /// The marked words, as they would be copied.
  String marked = '';

  @override
  Widget build(BuildContext context) {
    final area = SelectionArea(
      onSelectionChanged: (content) => marked = content?.plainText ?? '',
      child: DefaultSelectionStyle.merge(
        selectionColor: ManagementColors.selection,
        child: widget.child,
      ),
    );
    if (!widget.mouseOnly) return area;
    final mouse = RendererBinding.instance.mouseTracker;
    return ListenableBuilder(
      listenable: mouse,
      builder: (context, _) => mouse.mouseIsConnected ? area : widget.child,
    );
  }
}

/// How the parts of a message follow each other in copied text.
enum ManagementTextJoin {
  /// An empty line between them.
  paragraphs,

  /// One below the other.
  lines,

  /// The sign of a list item and what it says. Further lines are indented.
  item,

  /// Cells with a tab between them, one row on each line.
  table,
}

/// Keeps the line breaks of copied text, which a selection leaves out.
class ManagementJoinedText extends StatefulWidget {
  const ManagementJoinedText({
    super.key,
    required this.join,
    required this.child,
  });
  final ManagementTextJoin join;
  final Widget child;

  @override
  State<ManagementJoinedText> createState() => _ManagementJoinedTextState();
}

class _ManagementJoinedTextState extends State<ManagementJoinedText> {
  late final _parts = _Parts(widget.join);

  @override
  void didUpdateWidget(ManagementJoinedText old) {
    super.didUpdateWidget(old);
    _parts.join = widget.join;
  }

  @override
  void dispose() {
    _parts.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      SelectionContainer.maybeOf(context) == null
      ? widget.child
      : SelectionContainer(delegate: _parts, child: widget.child);
}

class _Parts extends StaticSelectionContainerDelegate {
  _Parts(this.join);
  ManagementTextJoin join;

  static double _top(Selectable part) =>
      MatrixUtils.transformPoint(part.getTransformTo(null), Offset.zero).dy;

  @override
  SelectedContent? getSelectedContent() {
    final marked = [
      for (final part in selectables)
        if (part.getSelectedContent()?.plainText case final text?
            when text.isNotEmpty)
          (part: part, text: text),
    ];
    if (marked.isEmpty) return null;
    final words = StringBuffer(marked.first.text);
    for (var i = 1; i < marked.length; i++) {
      final text = marked[i].text;
      words.write(switch (join) {
        ManagementTextJoin.paragraphs => '\n\n$text',
        ManagementTextJoin.lines => '\n$text',
        ManagementTextJoin.item =>
          ' ${text.replaceAll('\n', '\n${' ' * (marked.first.text.length + 1)}')}',
        ManagementTextJoin.table =>
          (_top(marked[i].part) - _top(marked[i - 1].part)).abs() < 1
              ? '\t$text'
              : '\n$text',
      });
    }
    return SelectedContent(plainText: words.toString());
  }
}
