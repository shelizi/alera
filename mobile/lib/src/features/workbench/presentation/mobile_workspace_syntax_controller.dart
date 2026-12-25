import 'dart:async';
import 'dart:math' as math;

import 'package:alera_editor_theme/alera_editor_theme.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_theme.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_occurrences.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

typedef MobileSyntaxWorker = Future<List<MobileSyntaxToken>> Function(
  MobileSyntaxRequest request,
);

Future<List<MobileSyntaxToken>> _parseSyntax(MobileSyntaxRequest request) =>
    compute(highlightMobileWorkspaceSyntax, request);

/// The color of one token kind when no editor theme is chosen.
Color? mobileSyntaxKindColor(MobileSyntaxKind? kind, Brightness brightness) {
  final dark = brightness == Brightness.dark;
  return switch (kind) {
    .keyword => dark ? const Color(0xffc792ea) : const Color(0xff7b1fa2),
    .string => dark ? const Color(0xffa5d6a7) : const Color(0xff236b33),
    .comment => dark ? const Color(0xff9e9e9e) : const Color(0xff666666),
    .number => dark ? const Color(0xffffc777) : const Color(0xff9a5200),
    .type => dark ? const Color(0xff80cbc4) : const Color(0xff00695c),
    .name => dark ? const Color(0xff90caf9) : const Color(0xff1759a6),
    .meta => dark ? const Color(0xffb0bec5) : const Color(0xff455a64),
    null => null,
  };
}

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
  String _themeName = mobileEditorSystemTheme;
  Map<String, TextStyle>? _preset;
  bool _disposed = false;
  bool _running = false;
  bool _pending = false;
  int _generation = 0;
  Timer? _timer;
  List<MobileSyntaxToken> _tokens = const [];
  TextSpan? _cachedSpan;
  TextStyle? _cachedStyle;
  Brightness? _cachedBrightness;
  Color? _cachedOccurrenceColor;
  Timer? _occurrenceTimer;
  bool _occurrenceEnabled = true;
  TextSelection? _observedSelection;
  TextRange? _observedComposing;
  List<MobileOccurrenceRange> _occurrences = const [];

  List<MobileOccurrenceRange> get selectionOccurrences => _occurrences;

  set selectionOccurrencesEnabled(bool enabled) {
    if (_disposed || _occurrenceEnabled == enabled) return;
    _occurrenceEnabled = enabled;
    _observeSelection(force: true);
    notifyListeners();
  }

  void _observeSelection({required bool force}) {
    if (!force &&
        _observedSelection == selection &&
        _observedComposing == value.composing) {
      return;
    }
    _observedSelection = selection;
    _observedComposing = value.composing;
    _occurrenceTimer?.cancel();
    _occurrenceTimer = null;
    if (_occurrences.isNotEmpty) {
      _occurrences = const [];
      _cachedSpan = null;
    }
    if (!_occurrenceEnabled || !mobileOccurrenceSelectionEligible(value)) {
      return;
    }
    _occurrenceTimer = Timer(mobileSelectionOccurrenceDebounce, () {
      _occurrenceTimer = null;
      if (_disposed || !_occurrenceEnabled) return;
      final matches = mobileWorkspaceSelectedOccurrences(value, _lineIndex);
      if (matches.isEmpty) return;
      _occurrences = matches;
      _cachedSpan = null;
      notifyListeners();
    });
  }

  MobileWorkspaceLineIndex get lineIndex => _lineIndex;
  bool get highlightEnabled => _enabled;
  bool get syntaxFits => _fits;
  bool get syntaxSupported => language != null;
  String get themeName => _themeName;
  TextStyle? get themeRootStyle => _preset?['root'];

  set themeName(String name) {
    final next = normalizeMobileEditorTheme(name);
    if (_disposed || _themeName == next) return;
    _themeName = next;
    _preset = editorSyntaxThemeEntryForName(next)?.theme;
    // Theme changes recolor the retained tokens; never restart the parser,
    // reset the text controller, or invalidate a pending parse.
    _cachedSpan = null;
    notifyListeners();
  }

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
    if (_disposed) return;
    final changed = text != _observedText;
    if (changed) {
      _observedText = text;
      _lineIndex = MobileWorkspaceLineIndex(text);
      _fits = mobileWorkspaceSyntaxFits(text);
      _invalidate();
      _schedule();
    }
    _observeSelection(force: changed);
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

  Color? _color(MobileSyntaxToken token, Brightness brightness) {
    final selected = _preset;
    if (selected != null) {
      return selected[token.scope]?.color ?? selected['root']?.color;
    }
    return mobileSyntaxKindColor(token.kind, brightness);
  }

  @override
  TextSpan buildTextSpan({
    required BuildContext context,
    TextStyle? style,
    required bool withComposing,
  }) {
    // Flutter owns IME composition decoration; do not split composing text.
    final tokens = _enabled ? _tokens : const <MobileSyntaxToken>[];
    if ((tokens.isEmpty && _occurrences.isEmpty) ||
        (withComposing &&
            value.isComposingRangeValid &&
            !value.composing.isCollapsed)) {
      return super.buildTextSpan(
        context: context,
        style: style,
        withComposing: withComposing,
      );
    }
    final theme = Theme.of(context);
    final brightness = theme.brightness;
    final occurrenceColor = theme.colorScheme.secondaryContainer.withValues(
      alpha: .65,
    );
    if (_cachedSpan != null &&
        style == _cachedStyle &&
        brightness == _cachedBrightness &&
        occurrenceColor == _cachedOccurrenceColor) {
      return _cachedSpan!;
    }
    // Merge two sorted, non-overlapping range streams. Split only at
    // syntax or occurrence boundaries, retaining syntax foreground colors.
    final spans = <TextSpan>[];
    var offset = 0;
    var tokenIndex = 0;
    var occurrenceIndex = 0;
    while (offset < text.length) {
      while (tokenIndex < tokens.length && tokens[tokenIndex].end <= offset) {
        tokenIndex++;
      }
      while (occurrenceIndex < _occurrences.length &&
          _occurrences[occurrenceIndex].end <= offset) {
        occurrenceIndex++;
      }
      final token = tokenIndex < tokens.length ? tokens[tokenIndex] : null;
      final occurrence = occurrenceIndex < _occurrences.length
          ? _occurrences[occurrenceIndex]
          : null;
      final inToken = token != null && token.start <= offset;
      final inOccurrence = occurrence != null && occurrence.start <= offset;
      final next = math.min(
        token == null
            ? text.length
            : inToken
            ? token.end
            : token.start,
        occurrence == null
            ? text.length
            : inOccurrence
            ? occurrence.end
            : occurrence.start,
      );
      spans.add(
        TextSpan(
          text: text.substring(offset, next),
          style: inToken || inOccurrence
              ? TextStyle(
                  color: inToken ? _color(token, brightness) : null,
                  backgroundColor: inOccurrence ? occurrenceColor : null,
                )
              : null,
        ),
      );
      offset = next;
    }
    _cachedStyle = style;
    _cachedBrightness = brightness;
    _cachedOccurrenceColor = occurrenceColor;
    return _cachedSpan = TextSpan(style: style, children: spans);
  }

  @override
  void dispose() {
    _disposed = true;
    _timer?.cancel();
    _occurrenceTimer?.cancel();
    removeListener(_draftChanged);
    super.dispose();
  }
}
