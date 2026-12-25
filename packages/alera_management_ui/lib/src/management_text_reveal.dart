import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/widgets.dart';

/// How much of a growing answer to show after one more step. A backlog clears
/// in a handful of steps however large it is, so the text never lags behind.
int managementRevealStep(String text, int shown) {
  if (shown >= text.length) return text.length;
  final backlog = text.length - shown;
  final int step = math.max(3, (backlog / 6).ceil());
  var next = shown + step;
  if (next >= text.length) return text.length;
  // Never show half of a surrogate pair.
  final unit = text.codeUnitAt(next);
  if (unit >= 0xDC00 && unit <= 0xDFFF) next++;
  return next;
}

/// Reveals text that arrived in chunks at an even pace.
///
/// A timer paces it rather than a ticker: each frame has a real cost on Linux,
/// and re-reading long Markdown on every vsync would starve typing.
class ManagementTextReveal extends StatefulWidget {
  const ManagementTextReveal({
    super.key,
    required this.text,
    required this.shown,
    required this.onShown,
    required this.builder,
  });
  final String text;

  /// Where to begin. Anything already read is passed as fully shown.
  final int shown;
  final ValueChanged<int> onShown;
  final Widget Function(BuildContext context, String text, bool complete)
  builder;

  @override
  State<ManagementTextReveal> createState() => _ManagementTextRevealState();
}

class _ManagementTextRevealState extends State<ManagementTextReveal> {
  late int _shown = math.min(widget.shown, widget.text.length);
  Timer? _timer;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _schedule();
  }

  @override
  void didUpdateWidget(covariant ManagementTextReveal oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.text == oldWidget.text) return;
    // Different text is a correction, not a continuation.
    if (!widget.text.startsWith(oldWidget.text)) _shown = widget.text.length;
    _schedule();
  }

  void _schedule() {
    if (_shown < widget.text.length &&
        MediaQuery.maybeDisableAnimationsOf(context) == true) {
      _shown = widget.text.length;
      widget.onShown(_shown);
    }
    if (_shown >= widget.text.length || _timer != null) return;
    final milliseconds = widget.text.length < 8000
        ? 50
        : widget.text.length < 24000
        ? 100
        : 200;
    _timer = Timer(Duration(milliseconds: milliseconds), () {
      _timer = null;
      setState(() => _shown = managementRevealStep(widget.text, _shown));
      widget.onShown(_shown);
      _schedule();
    });
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final complete = _shown >= widget.text.length;
    return widget.builder(
      context,
      complete ? widget.text : widget.text.substring(0, _shown),
      complete,
    );
  }
}
