/// A measured, bounded replay budget, independent of the Flutter scheduler.
///
/// Restore writes block the UI isolate even though the TerminalView is hidden.
/// Begin conservatively, then earn larger writes on cheap saturated samples.
/// The time target is advisory: a single expensive escape sequence or GC may
/// still exceed it, but subsequent frames reduce their work.
class TerminalRestoreParseBudget {
  TerminalRestoreParseBudget({
    required this.maxChars,
    this.target = const Duration(milliseconds: 4),
  }) : assert(maxChars >= 2),
       assert(target > Duration.zero),
       _chars = maxChars < initialChars ? maxChars : initialChars;

  static const initialChars = 8 * 1024;
  static const minChars = 1024;
  static const _growthStep = 8 * 1024;
  static const _quantum = 256;

  final int maxChars;
  final Duration target;
  int _chars;

  int get chars => _chars;

  void record({required int written, required Duration elapsed}) {
    if (written <= 0) return;
    final limit = maxChars < minChars ? maxChars : minChars;
    final micros = elapsed.inMicroseconds;
    final targetMicros = target.inMicroseconds;
    if (micros > targetMicros) {
      // Use actual written chars, including a short but expensive write.
      // Shrink promptly when a device/sequence costs more than predicted.
      final proportional = (written * targetMicros) ~/ micros;
      final quantized = (proportional ~/ _quantum) * _quantum;
      _chars = quantized.clamp(limit, _chars).toInt();
      return;
    }
    // Partial samples cannot prove the parser can sustain a larger budget.
    // A surrogate boundary can leave one UTF-16 code unit unused.
    if (written < _chars - 1 || micros >= targetMicros ~/ 2) return;
    final growth = (_chars ~/ 2).clamp(_quantum, _growthStep).toInt();
    _chars = (_chars + growth).clamp(limit, maxChars).toInt();
  }
}
