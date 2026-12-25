import 'dart:ui' show Brightness;

import 'package:flutter/painting.dart';
import 'package:re_highlight/languages/all.dart';
import 'package:re_highlight/re_highlight.dart';
import 'package:re_highlight/styles/github-dark.dart';
import 'package:re_highlight/styles/github.dart';

// Explicit fence languages only. Never guess a grammar from Agent content.
const _aliases = {
  'js': 'javascript',
  'jsx': 'javascript',
  'mjs': 'javascript',
  'ts': 'typescript',
  'tsx': 'typescript',
  'py': 'python',
  'rs': 'rust',
  'rb': 'ruby',
  'sh': 'bash',
  'shell': 'bash',
  'zsh': 'bash',
  'ps1': 'powershell',
  'pwsh': 'powershell',
  'yml': 'yaml',
  'jsonc': 'json',
  'toml': 'ini',
  'html': 'xml',
  'svg': 'xml',
  'c++': 'cpp',
  'c#': 'csharp',
  'cs': 'csharp',
  'kt': 'kotlin',
  'md': 'markdown',
  'patch': 'diff',
  'proto': 'protobuf',
};
const _languages = {
  'dart',
  'rust',
  'python',
  'javascript',
  'typescript',
  'json',
  'yaml',
  'ini',
  'go',
  'java',
  'kotlin',
  'csharp',
  'c',
  'cpp',
  'xml',
  'css',
  'scss',
  'php',
  'ruby',
  'bash',
  'powershell',
  'dos',
  'sql',
  'swift',
  'lua',
  'markdown',
  'diff',
  'dockerfile',
  'cmake',
  'protobuf',
  'makefile',
};

const managementCodeMaxUnits = 8192;
const managementCodeMaxLine = 1024;
const managementCodeMaxBlocks = 8;
const managementCodeMessageBudget = 24576;

Map<String, TextStyle> managementCodeTheme(Brightness brightness) =>
    brightness == Brightness.dark ? githubDarkTheme : githubTheme;

/// Without the background of the theme, because the frame around it has one.
TextStyle managementCodeBase(Brightness brightness) => TextStyle(
  color: managementCodeTheme(brightness)['root']!.color,
  fontFamily: 'JetBrains Mono',
  fontSize: 12,
);

/// Bounded local highlighting; exact text is verified after rendering.
/// Return null for unknown fences, oversized inputs and parser failures.
TextSpan? highlightManagementCode(
  String raw,
  String language,
  Brightness brightness,
) {
  if (raw.isEmpty ||
      raw.length > managementCodeMaxUnits ||
      raw.split('\n').any((line) => line.length > managementCodeMaxLine) ||
      language.length > 32) {
    return null;
  }
  final lower = language.trim().toLowerCase();
  final canonical = _aliases[lower] ?? lower;
  if (!_languages.contains(canonical) ||
      !builtinAllLanguages.containsKey(canonical)) {
    return null;
  }
  try {
    final highlighter = Highlight();
    // Embedded grammars use this same bounded set of local languages.
    for (final id in _languages) {
      final grammar = builtinAllLanguages[id];
      if (grammar != null) highlighter.registerLanguage(id, grammar);
    }
    final renderer = TextSpanRenderer(
      managementCodeBase(brightness),
      managementCodeTheme(brightness),
    );
    highlighter.highlight(code: raw, language: canonical).render(renderer);
    final span = renderer.span;
    if (span == null ||
        span.toPlainText(includeSemanticsLabels: false) != raw) {
      return null;
    }
    var count = 0;
    bool bounded(TextSpan node, int depth) {
      if (++count > 2048 || depth > 24) return false;
      return (node.children ?? const <InlineSpan>[]).every(
        (child) => child is TextSpan && bounded(child, depth + 1),
      );
    }

    return bounded(span, 0) ? span : null;
  } on Object {
    return null;
  }
}
