import 'dart:async';

import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

typedef MobileSyntaxWorker = Future<List<MobileSyntaxToken>> Function(
  MobileSyntaxRequest request,
);

Future<List<MobileSyntaxToken>> _parseSyntax(MobileSyntaxRequest request) =>
    compute(highlightMobileWorkspaceSyntax, request);

/// A regular Flutter editor controller with optional, color-only syntax spans.
/// Never modifies the draft, selection, composing range, or original save hash.
class MobileWorkspaceSyntaxController extends TextEditingController {
  MobileWorkspaceSyntaxController({
    required String path,
    required String text,
    MobileSyntaxWorker? worker,
    this.debounce = const Duration(milliseconds: 180),
  }) : language = mobileWorkspaceSyntaxLanguage(path),
       _worker = worker ?? _parseSyntax,
       _observedText = text,
       _lineIndex = MobileWorkspaceLineIndex(text),
       super(text: text) {
    _fits = mobileWorkspaceSyntaxFits(text);
    addListener(_draftChanged);
    _schedule();
  }

  final String? language;
  final MobileSyntaxWorker _worker;
  final Duration debounce;
  String _observedText;
  MobileWorkspaceLineIndex _lineIndex;
  late bool _fits;
  bool _enabled = true;
  bool _disposed = false;
  bool _running = false;
  bool _pending = false;
  int _generation = 0;
  Timer? _timer;
  List<MobileSyntaxToken> _tokens = const [];
  TextSpan? _cachedSpan;
  TextStyle? _cachedStyle;
  Brightness? _cachedBrightness;

  MobileWorkspaceLineIndex get lineIndex => _lineIndex;
  bool get highlightEnabled => _enabled;
  bool get syntaxFits => _fits;
  bool get syntaxSupported => language != null;
  bool get _canParse =>
      !_disposed && _enabled && _fits && language != null && text.isNotEmpty;

  set highlightEnabled(bool enabled) {
    if (_enabled == enabled || _disposed) return;
    _enabled = enabled;
    _invalidate();
    _schedule();
    notifyListeners();
  }

  void _invalidate() {
    _generation++;
    _timer?.cancel();
    _timer = null;
    _pending = false;
    _tokens = const [];
    _cachedSpan = null;
  }

  void _draftChanged() {
    if (_disposed || text == _observedText) return;
    _observedText = text;
    _lineIndex = MobileWorkspaceLineIndex(text);
    _fits = mobileWorkspaceSyntaxFits(text);
    _invalidate();
    _schedule();
  }

  void _schedule() {
    if (!_canParse) return;
    _timer = Timer(debounce, () {
      _timer = null;
      unawaited(_parse());
    });
  }

  Future<void> _parse() async {
    if (!_canParse) return;
    if (_running) {
      _pending = true;
      return;
    }
    _running = true;
    final generation = _generation;
    final source = text;
    try {
      final result = await _worker((text: source, language: language!));
      if (_disposed || generation != _generation || source != text) return;
      var previousEnd = 0;
      if (result.length <= maxMobileSyntaxTokens &&
          result.every((token) {
            final valid =
                token.start >= previousEnd &&
                token.start < token.end &&
                token.end <= source.length &&
                _isScalarBoundary(source, token.start) &&
                _isScalarBoundary(source, token.end);
            previousEnd = token.end;
            return valid;
          })) {
        _tokens = List.unmodifiable(result);
        _cachedSpan = null;
        notifyListeners();
      }
    } on Object {
      // A failed grammar must never prevent typing or saving.
    } finally {
      _running = false;
      if (_pending && _canParse) {
        _pending = false;
        unawaited(_parse());
      }
    }
  }

  static bool _isScalarBoundary(String source, int offset) {
    if (offset <= 0 || offset >= source.length) return true;
    final previous = source.codeUnitAt(offset - 1);
    final next = source.codeUnitAt(offset);
    return !(previous >= 0xd800 &&
        previous <= 0xdbff &&
        next >= 0xdc00 &&
        next <= 0xdfff);
  }

  Color _color(MobileSyntaxKind kind, Brightness brightness) {
    final dark = brightness == Brightness.dark;
    return switch (kind) {
      .keyword => dark ? const Color(0xffc792ea) : const Color(0xff7b1fa2),
      .string => dark ? const Color(0xffa5d6a7) : const Color(0xff236b33),
      .comment => dark ? const Color(0xff9e9e9e) : const Color(0xff666666),
      .number => dark ? const Color(0xffffc777) : const Color(0xff9a5200),
      .type => dark ? const Color(0xff80cbc4) : const Color(0xff00695c),
      .name => dark ? const Color(0xff90caf9) : const Color(0xff1759a6),
      .meta => dark ? const Color(0xffb0bec5) : const Color(0xff455a64),
    };
  }

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    // Flutter owns IME composition decoration; do not split composing text.
    if (!_enabled ||
        _tokens.isEmpty ||
        (withComposing &&
            value.isComposingRangeValid &&
            !value.composing.isCollapsed)) {
      return super.buildTextSpan(
        context: context,
        style: style,
        withComposing: withComposing,
      );
    }
    final brightness = Theme.of(context).brightness;
    if (_cachedSpan != null &&
        style == _cachedStyle &&
        brightness == _cachedBrightness) {
      return _cachedSpan!;
    }
    final spans = <TextSpan>[];
    var offset = 0;
    for (final token in _tokens) {
      if (offset < token.start) {
        spans.add(TextSpan(text: text.substring(offset, token.start)));
      }
      spans.add(
        TextSpan(
          text: text.substring(token.start, token.end),
          style: TextStyle(color: _color(token.kind, brightness)),
        ),
      );
      offset = token.end;
    }
    if (offset < text.length) {
      spans.add(TextSpan(text: text.substring(offset)));
    }
    _cachedStyle = style;
    _cachedBrightness = brightness;
    return _cachedSpan = TextSpan(style: style, children: spans);
  }

  @override
  void dispose() {
    _disposed = true;
    _timer?.cancel();
    removeListener(_draftChanged);
    super.dispose();
  }
}
