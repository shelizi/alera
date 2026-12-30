import 'dart:math' as math;

import 'package:flutter/widgets.dart';

import 'management_chat_cadence.dart';

/// How much of a growing answer to show after one more step. A backlog clears
/// in a handful of steps however large it is, so the text never lags behind.
int managementRevealStep(String text, int shown) {
  if (shown >= text.length) return text.length;
  final backlog = text.length - shown;
  final int step = math.max(3, (backlog / 3).ceil());
  var next = shown + step;
  if (next >= text.length) return text.length;
  // Never show half of a surrogate pair.
  final unit = text.codeUnitAt(next);
  if (unit >= 0xDC00 && unit <= 0xDFFF) next++;
  return next;
}

/// Reveals text that arrived in chunks on the shared chat cadence.
///
/// A shared 100 ms timer paces it rather than a ticker: each frame has a real
/// cost on Linux, and re-reading long Markdown on every vsync would starve
/// typing.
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
  bool _listening = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _syncCadence();
  }

  @override
  void didUpdateWidget(covariant ManagementTextReveal oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.text == oldWidget.text) return;
    // Different text is a correction, not a continuation.
    if (!widget.text.startsWith(oldWidget.text)) _shown = widget.text.length;
    _syncCadence();
  }

  void _syncCadence() {
    if (_shown < widget.text.length &&
        MediaQuery.maybeDisableAnimationsOf(context) == true) {
      _shown = widget.text.length;
      widget.onShown(_shown);
    }
    final want = _shown < widget.text.length;
    if (want && !_listening) {
      _listening = true;
      ManagementChatCadence.instance.addListener(_onTick);
    } else if (!want && _listening) {
      _stopListening();
    }
  }

  void _onTick() {
    if (!mounted) {
      _stopListening();
      return;
    }
    final stepTicks = widget.text.length < 24000 ? 1 : 2;
    if (stepTicks > 1 && ManagementChatCadence.instance.tick % stepTicks != 0) {
      return;
    }
    final next = managementRevealStep(widget.text, _shown);
    if (next == _shown) {
      _stopListening();
      return;
    }
    setState(() => _shown = next);
    widget.onShown(_shown);
    if (_shown >= widget.text.length) _stopListening();
  }

  void _stopListening() {
    if (!_listening) return;
    _listening = false;
    ManagementChatCadence.instance.removeListener(_onTick);
  }

  @override
  void dispose() {
    _stopListening();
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
