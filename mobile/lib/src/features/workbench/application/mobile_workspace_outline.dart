import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';

const maxMobileOutlineSymbols = 1000;

typedef MobileOutlineSymbol = ({
  String name,
  String kind,
  int line,
  int offset,
});

typedef MobileOutlineResult = ({
  List<MobileOutlineSymbol> symbols,
  bool limited,
  bool tooLarge,
});

const _supported = {
  'rust',
  'python',
  'javascript',
  'typescript',
  'dart',
  'go',
  'markdown',
};

String? mobileWorkspaceOutlineLanguage(String path) {
  final language = mobileWorkspaceSyntaxLanguage(path);
  return _supported.contains(language) ? language : null;
}

typedef _DeclarationRule = ({RegExp pattern, String? kind});

List<_DeclarationRule> _rules(String language) => switch (language) {
  'rust' => [
    (
      pattern: RegExp(
        r'^(\s*(?:pub(?:\([^)\n]*\))?\s+)?(?:(?:async|unsafe|const)\s+)*(fn|struct|enum|trait|mod|type|union)\s+)([A-Za-z_][A-Za-z0-9_]*)\b',
      ),
      kind: null,
    ),
  ],
  'python' => [
    (
      pattern: RegExp(
        r'^(\s*(?:async\s+)?(def|class)\s+)([A-Za-z_][A-Za-z0-9_]*)\b',
      ),
      kind: null,
    ),
  ],
  'javascript' || 'typescript' => [
    (
      pattern: RegExp(
        r'^(\s*(?:(?:export|default|declare|abstract|async)\s+)*(function|class|interface|enum|type|namespace)\s+\*?\s*)([A-Za-z_$][A-Za-z0-9_$]*)(?![A-Za-z0-9_$])',
      ),
      kind: null,
    ),
    (
      pattern: RegExp(
        r'^(\s*(?:export\s+)?(?:const|let|var)\s+)([A-Za-z_$][A-Za-z0-9_$]*)\s*=\s*(?:async\s+)?(?:\([^()\n]*\)|[A-Za-z_$][A-Za-z0-9_$]*)\s*=>',
      ),
      kind: 'function',
    ),
  ],
  'dart' => [
    (
      pattern: RegExp(
        r'^(\s*(?:(?:abstract|base|final|sealed|interface)\s+)*(class|mixin|enum|extension|typedef)\s+)([A-Za-z_][A-Za-z0-9_]*)\b',
      ),
      kind: null,
    ),
    (
      pattern: RegExp(
        r'^(\s*(?:(?:static|external|abstract)\s+)*(?:void|int|double|num|bool|String|dynamic|Future(?:<[^<>\n]+>)?|Stream(?:<[^<>\n]+>)?|[A-Z][A-Za-z0-9_]*(?:<[^<>\n]+>)?)\??\s+)([A-Za-z_][A-Za-z0-9_]*)\s*\(',
      ),
      kind: 'function',
    ),
  ],
  'go' => [
    (
      pattern: RegExp(
        r'^(\s*func\s+(?:\([^)\n]*\)\s+)?)([A-Za-z_][A-Za-z0-9_]*)\s*\(',
      ),
      kind: 'func',
    ),
    (pattern: RegExp(r'^(\s*(type)\s+)([A-Za-z_][A-Za-z0-9_]*)\b'), kind: null),
  ],
  _ => const [],
};

/// A bounded local declaration outline, not an LSP symbol index.
/// Reuse syntax tokens to reject declarations in comments and strings.
/// Unsupported/oversized files return no candidates rather than guessing.
MobileOutlineResult buildMobileWorkspaceOutline(MobileSyntaxRequest request) {
  final text = request.text;
  if (!mobileWorkspaceSyntaxFits(text)) {
    return (symbols: const [], limited: false, tooLarge: true);
  }
  final language = request.language;
  if (!_supported.contains(language) || text.isEmpty) {
    return (symbols: const [], limited: false, tooLarge: false);
  }
  final rules = _rules(language);
  final tokens = language == 'markdown'
      ? const <MobileSyntaxToken>[]
      : highlightMobileWorkspaceSyntax(request);
  if (language != 'markdown' && tokens.isEmpty) {
    return (symbols: const [], limited: false, tooLarge: false);
  }
  final blocked = tokens
      .where(
        (t) =>
            t.kind == MobileSyntaxKind.comment ||
            t.kind == MobileSyntaxKind.string,
      )
      .toList();
  var blockIndex = 0;
  bool overlapsBlocked(int start, int end) {
    while (blockIndex < blocked.length && blocked[blockIndex].end <= start) {
      blockIndex++;
    }
    return blockIndex < blocked.length && blocked[blockIndex].start < end;
  }

  final index = MobileWorkspaceLineIndex(text);
  final symbols = <MobileOutlineSymbol>[];
  final heading = RegExp(r'^( {0,3}#{1,6}[ \t]+)(.+?)\s*$');
  final fence = RegExp(r'^ {0,3}(\x60{3,}|~{3,})(.*)$');
  final closingHashes = RegExp(r'[ \t]+#+[ \t]*$');
  String? fenceChar;
  var fenceSize = 0;
  for (var line = 0; line < index.starts.length; line++) {
    final start = index.starts[line];
    var end = line + 1 < index.starts.length
        ? index.starts[line + 1] - 1
        : text.length;
    if (end > start && text.codeUnitAt(end - 1) == 13) end--;
    final source = text.substring(start, end);
    MobileOutlineSymbol? symbol;
    if (language == 'markdown') {
      final fenceMatch = fence.firstMatch(source);
      if (fenceMatch != null) {
        final marker = fenceMatch.group(1)!;
        if (fenceChar == null) {
          fenceChar = marker[0];
          fenceSize = marker.length;
        } else if (fenceChar == marker[0] &&
            marker.length >= fenceSize &&
            fenceMatch.group(2)!.trim().isEmpty) {
          fenceChar = null;
        }
        continue;
      }
      if (fenceChar != null) continue;
      final match = heading.firstMatch(source);
      if (match != null) {
        final raw = match.group(2)!;
        final name = raw.replaceFirst(closingHashes, '').trim();
        if (name.isNotEmpty) {
          final offset = start + match.group(1)!.length + raw.indexOf(name);
          symbol = (
            name: name,
            kind: 'heading',
            line: line + 1,
            offset: offset,
          );
        }
      }
    } else {
      for (final rule in rules) {
        final match = rule.pattern.firstMatch(source);
        if (match == null) continue;
        final kind = rule.kind ?? match.group(2)!;
        final name = match.group(rule.kind == null ? 3 : 2)!;
        // The first group is precisely the prefix before the name.
        final offset = start + match.start + match.group(1)!.length;
        if (text.substring(offset, offset + name.length) != name) continue;
        final firstCode = start + source.indexOf(RegExp(r'\S'));
        if (overlapsBlocked(firstCode, offset + name.length)) continue;
        symbol = (name: name, kind: kind, line: line + 1, offset: offset);
        break;
      }
    }
    if (symbol != null) {
      if (symbols.length == maxMobileOutlineSymbols) {
        return (symbols: symbols, limited: true, tooLarge: false);
      }
      symbols.add(symbol);
    }
  }
  return (symbols: symbols, limited: false, tooLarge: false);
}
