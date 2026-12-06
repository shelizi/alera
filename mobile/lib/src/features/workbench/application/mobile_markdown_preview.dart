enum MobileMarkdownLineKind { heading, list, quote, code, normal }

class MobileMarkdownLine {
  const MobileMarkdownLine({
    required this.text,
    required this.kind,
    this.level = 0,
  });

  final String text;
  final MobileMarkdownLineKind kind;
  final int level;
}

/// Render a small, intentionally passive Markdown preview without opening
/// remote images, following links, or executing workspace HTML/JS.
List<MobileMarkdownLine> parsePassiveMarkdown(String source) {
  String? fence;
  var fenceLength = 0;
  final result = <MobileMarkdownLine>[];
  final fencePattern = RegExp(r'^ {0,3}(`{3,}|~{3,})(.*)$');
  final headingPattern = RegExp(r'^ {0,3}(#{1,6})[ \t]+(.+?)\s*$');
  for (final raw in source.split('\n')) {
    final line = raw.endsWith('\r') ? raw.substring(0, raw.length - 1) : raw;
    final marker = fencePattern.firstMatch(line);
    if (fence != null) {
      if (marker != null &&
          marker.group(1)![0] == fence &&
          marker.group(1)!.length >= fenceLength &&
          marker.group(2)!.trim().isEmpty) {
        fence = null;
        result.add(const MobileMarkdownLine(text: '', kind: .code));
      } else {
        result.add(MobileMarkdownLine(text: line, kind: .code));
      }
      continue;
    }
    if (marker != null) {
      fence = marker.group(1)![0];
      fenceLength = marker.group(1)!.length;
      result.add(const MobileMarkdownLine(text: '', kind: .code));
      continue;
    }
    final heading = headingPattern.firstMatch(line);
    if (heading != null) {
      result.add(
        MobileMarkdownLine(
          text: heading
              .group(2)!
              .replaceFirst(RegExp(r'[ \t]+#+$'), '')
              .trimRight(),
          kind: .heading,
          level: heading.group(1)!.length,
        ),
      );
      continue;
    }
    final trimmed = line.trimLeft();
    if (RegExp(r'^([-*+]\s|\d+\.\s)').hasMatch(trimmed)) {
      result.add(MobileMarkdownLine(text: trimmed, kind: .list));
    } else if (trimmed.startsWith('> ')) {
      result.add(MobileMarkdownLine(text: trimmed.substring(2), kind: .quote));
    } else {
      result.add(MobileMarkdownLine(text: line, kind: .normal));
    }
  }
  return result;
}

/// Match Classic's saved heading slugs (including non-ASCII letters and
/// numbers), but do not match headings inside fenced code blocks.
String mobileMarkdownHeadingSlug(String heading) => heading
    .trim()
    .toLowerCase()
    .replaceAll(RegExp(r'[`*_~]'), '')
    .replaceAll(RegExp(r'[^\p{L}\p{N}\s-]', unicode: true), '')
    .replaceAll(RegExp(r'\s+'), '-')
    .replaceAll(RegExp(r'-+'), '-');

int? mobileMarkdownHeadingIndex(
  List<MobileMarkdownLine> lines,
  String fragment,
) {
  final target = fragment.trim().toLowerCase();
  if (target.isEmpty) return null;
  for (var i = 0; i < lines.length; i++) {
    if (lines[i].kind == MobileMarkdownLineKind.heading &&
        mobileMarkdownHeadingSlug(lines[i].text) == target) {
      return i;
    }
  }
  return null;
}

bool isMarkdownWorkspaceFile(String path) {
  final normalized = path.toLowerCase();
  return normalized.endsWith('.md') || normalized.endsWith('.markdown');
}
