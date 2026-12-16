import 'dart:convert';

enum CodeReviewSeverity { critical, high, medium, low }

enum CodeReviewSide { before, after }

final class CodeReviewAnchor {
  const CodeReviewAnchor({
    required this.row,
    required this.path,
    required this.line,
    required this.side,
    required this.evidence,
  });
  final int row;
  final String path;
  final int line;
  final CodeReviewSide side;
  final String evidence;
}

final class CodeReviewFinding {
  const CodeReviewFinding({
    required this.severity,
    required this.anchor,
    required this.title,
    required this.explanation,
    required this.suggestion,
  });
  final CodeReviewSeverity severity;
  final CodeReviewAnchor anchor;
  final String title;
  final String explanation;
  final String suggestion;
}

final class CodeReviewResult {
  CodeReviewResult._({
    required List<String> summaries,
    required List<CodeReviewFinding> findings,
    required this.agentLabel,
    required this.model,
    required this.skippedChunks,
  }) : summaries = List.unmodifiable(summaries),
       findings = List.unmodifiable(findings);

  final List<String> summaries;
  final List<CodeReviewFinding> findings;
  final String agentLabel;
  final String model;
  final int skippedChunks;

  /// Deserialize only the final, source-validated Rust receipt. Raw model
  /// proposals and unified-diff row indexing never enter this UI layer.
  factory CodeReviewResult.fromNativeReceipt(
    String receipt, {
    required String agentLabel,
    required String model,
    required int expectedChunks,
    required int skippedChunks,
  }) {
    if (utf8.encode(receipt).length > 512 * 1024) {
      throw const FormatException('Code Review receipt exceeds the limit.');
    }
    final value = jsonDecode(receipt) as Map<String, dynamic>;
    final summaries = (value['summaries'] as List).cast<String>();
    final rawFindings = value['findings'] as List;
    if (summaries.length != expectedChunks ||
        rawFindings.length > expectedChunks * 50 ||
        value['skippedChunks'] != skippedChunks) {
      throw const FormatException('Incomplete native Code Review receipt.');
    }
    final findings = <CodeReviewFinding>[];
    for (final raw in rawFindings) {
      final finding = raw as Map<String, dynamic>;
      final anchor = finding['anchor'] as Map<String, dynamic>;
      findings.add(
        CodeReviewFinding(
          severity: CodeReviewSeverity.values.byName(
            finding['severity'] as String,
          ),
          anchor: CodeReviewAnchor(
            row: anchor['row'] as int,
            path: anchor['path'] as String,
            line: anchor['line'] as int,
            side: CodeReviewSide.values.byName(anchor['side'] as String),
            evidence: anchor['evidence'] as String,
          ),
          title: finding['title'] as String,
          explanation: finding['explanation'] as String,
          suggestion: finding['suggestion'] as String,
        ),
      );
    }
    return CodeReviewResult._(
      summaries: summaries,
      findings: findings,
      agentLabel: agentLabel,
      model: model,
      skippedChunks: skippedChunks,
    );
  }
}
