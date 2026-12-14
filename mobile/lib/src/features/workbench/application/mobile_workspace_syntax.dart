import 'package:alera_editor_theme/alera_editor_theme.dart';
import 'package:flutter/painting.dart';
import 'package:re_highlight/languages/all.dart';
import 'package:re_highlight/re_highlight.dart';

/// Keep the Dart grammar engine off the typing path and bound its input.
const maxMobileSyntaxCodeUnits = 64 * 1024;
const maxMobileSyntaxLineCodeUnits = 4096;
const maxMobileSyntaxTokens = 12000;

const _languagesByName = {
  'dockerfile': 'dockerfile',
  'makefile': 'makefile',
  'cmakelists.txt': 'cmake',
  'gemfile': 'ruby',
  'rakefile': 'ruby',
  'podfile': 'ruby',
  '.gitignore': 'ini',
  '.env': 'ini',
};

const _languagesByExtension = {
  'dart': 'dart',
  'rs': 'rust',
  'py': 'python',
  'pyw': 'python',
  'js': 'javascript',
  'mjs': 'javascript',
  'cjs': 'javascript',
  'jsx': 'javascript',
  'ts': 'typescript',
  'tsx': 'typescript',
  'json': 'json',
  'jsonc': 'json',
  'yaml': 'yaml',
  'yml': 'yaml',
  'toml': 'ini',
  'ini': 'ini',
  'properties': 'properties',
  'go': 'go',
  'java': 'java',
  'kt': 'kotlin',
  'kts': 'kotlin',
  'cs': 'csharp',
  'c': 'c',
  'h': 'c',
  'cpp': 'cpp',
  'cc': 'cpp',
  'cxx': 'cpp',
  'hpp': 'cpp',
  'html': 'xml',
  'htm': 'xml',
  'xml': 'xml',
  'svg': 'xml',
  'css': 'css',
  'scss': 'scss',
  'sass': 'scss',
  'less': 'less',
  'php': 'php',
  'rb': 'ruby',
  'sh': 'bash',
  'bash': 'bash',
  'zsh': 'bash',
  'ps1': 'powershell',
  'bat': 'dos',
  'cmd': 'dos',
  'sql': 'sql',
  'swift': 'swift',
  'lua': 'lua',
  'md': 'markdown',
  'markdown': 'markdown',
  'diff': 'diff',
  'patch': 'diff',
  'dockerfile': 'dockerfile',
  'cmake': 'cmake',
  'gradle': 'gradle',
  'proto': 'protobuf',
};

String? mobileWorkspaceSyntaxLanguage(String path) {
  final name = path.replaceAll('\\', '/').split('/').last.toLowerCase();
  final extension = name.lastIndexOf('.');
  final language =
      _languagesByName[name] ??
      (extension < 0
          ? null
          : _languagesByExtension[name.substring(extension + 1)]);
  return language != null && builtinAllLanguages.containsKey(language)
      ? language
      : null;
}

bool mobileWorkspaceSyntaxFits(String text) {
  if (text.length > maxMobileSyntaxCodeUnits) return false;
  var start = 0;
  for (var i = 0; i < text.length; i++) {
    if (text.codeUnitAt(i) == 10) {
      start = i + 1;
    } else if (i - start >= maxMobileSyntaxLineCodeUnits) {
      return false;
    }
  }
  return true;
}

enum MobileSyntaxKind { keyword, string, comment, number, type, name, meta }

typedef MobileSyntaxToken = ({
  int start,
  int end,
  MobileSyntaxKind? kind,
  String scope,
});
typedef MobileSyntaxRequest = ({String text, String language});

const _scopeKinds = <String, MobileSyntaxKind>{
  'keyword': .keyword,
  'meta-keyword': .keyword,
  'template-tag': .keyword,
  'selector-tag': .keyword,
  'string': .string,
  'meta-string': .string,
  'regexp': .string,
  'comment': .comment,
  'quote': .comment,
  'number': .number,
  'literal': .number,
  'built_in': .type,
  'type': .type,
  'title.class_': .type,
  'class-title': .type,
  'attr': .type,
  'attribute': .type,
  'function': .name,
  'title': .name,
  'title.function_': .name,
  'name': .name,
  'variable': .name,
  'selector-class': .name,
  'selector-id': .name,
  'meta': .meta,
  'operator': .meta,
  'tag': .meta,
  'section': .name,
  'bullet': .meta,
  'addition': .string,
  'deletion': .keyword,
};

/// Worker entry point. Render with marker colors to recover grammar token
/// ranges, then discard the spans. Every returned range refers to the exact
/// original UTF-16 draft; malformed output falls back to plain text.
List<MobileSyntaxToken> highlightMobileWorkspaceSyntax(
  MobileSyntaxRequest request,
) {
  final text = request.text;
  if (text.isEmpty || !mobileWorkspaceSyntaxFits(text)) return const [];
  final mode = builtinAllLanguages[request.language];
  if (mode == null) return const [];
  try {
    final highlight = Highlight();
    // Support common embedded languages without registering every grammar.
    for (final id in {
      ..._languagesByExtension.values,
      ..._languagesByName.values,
    }) {
      final grammar = builtinAllLanguages[id];
      if (grammar != null) highlight.registerLanguage(id, grammar);
    }
    final scopes = <String>{
      ..._scopeKinds.keys,
      for (final entry in editorSyntaxThemeCatalog) ...entry.theme.keys,
    }..remove('root');
    final markerColors = <String, Color>{
      for (final (index, scope) in scopes.indexed)
        scope: Color(0xff000001 + index),
    };
    final renderer = TextSpanRenderer(const TextStyle(), {
      for (final entry in markerColors.entries)
        entry.key: TextStyle(color: entry.value),
    });
    highlight
        .highlight(code: text, language: request.language)
        .render(renderer);
    final span = renderer.span;
    if (span == null ||
        span.toPlainText(includeSemanticsLabels: false) != text) {
      return const [];
    }
    final scopesByColor = {
      for (final entry in markerColors.entries) entry.value: entry.key,
    };
    final tokens = <MobileSyntaxToken>[];
    var offset = 0;
    void visit(
      TextSpan current,
      String? inherited,
      MobileSyntaxKind? inheritedKind,
    ) {
      final color = current.style?.color;
      final scope = color == null ? inherited : scopesByColor[color];
      final kind = _scopeKinds[scope] ?? inheritedKind;
      final length = current.text?.length ?? 0;
      final end = offset + length;
      if (scope != null && length > 0) {
        if (tokens.length >= maxMobileSyntaxTokens) {
          throw const FormatException('Syntax token budget exceeded');
        }
        if (tokens.isNotEmpty &&
            tokens.last.end == offset &&
            tokens.last.scope == scope &&
            tokens.last.kind == kind) {
          tokens[tokens.length - 1] = (
            start: tokens.last.start,
            end: end,
            kind: kind,
            scope: scope,
          );
        } else {
          tokens.add((start: offset, end: end, kind: kind, scope: scope));
        }
      }
      offset = end;
      for (final child in current.children ?? const <InlineSpan>[]) {
        if (child is! TextSpan) {
          throw const FormatException('Non-text syntax span');
        }
        visit(child, scope, kind);
      }
    }

    visit(span, null, null);
    return offset == text.length ? tokens : const [];
  } on Object {
    return const [];
  }
}

/// Logical line offsets are independent of the editor's visual wrapping.
class MobileWorkspaceLineIndex {
  MobileWorkspaceLineIndex(String text)
    : starts = List.unmodifiable([
        0,
        for (var i = 0; i < text.length; i++)
          if (text.codeUnitAt(i) == 10) i + 1,
      ]),
      textLength = text.length;

  final List<int> starts;
  final int textLength;

  int lineAt(int offset) {
    final target = offset.clamp(0, textLength);
    var low = 0;
    var high = starts.length;
    while (low < high) {
      final mid = (low + high) ~/ 2;
      if (starts[mid] <= target) {
        low = mid + 1;
      } else {
        high = mid;
      }
    }
    return low - 1;
  }
}
