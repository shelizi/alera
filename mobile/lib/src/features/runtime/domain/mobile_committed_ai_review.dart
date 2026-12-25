import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_language_navigation.dart'
    show mobileNavigationPath, newMobileNavigationToken;

const mobileCommittedAiReviewPreparationCapability =
    'mobileCommittedAiReviewPreparationV1';
const mobileCommittedAiReviewCapability = 'mobileCommittedAiReviewV1';
const mobileWorkingTreeReadingDiffCapability = 'mobileWorkingTreeReadingDiffV1';
const maxMobileCommittedAiReviewResultBytes = 512 * 1024;

enum MobileCommittedAiReviewKind { readingDiff, codeReview }

enum MobileReadingDiffArea { all, staged, unstaged, untracked }

extension MobileReadingDiffAreaLabel on MobileReadingDiffArea {
  String get label => switch (this) {
    MobileReadingDiffArea.all => 'All working-tree changes',
    MobileReadingDiffArea.staged => 'Staged',
    MobileReadingDiffArea.unstaged => 'Unstaged',
    MobileReadingDiffArea.untracked => 'Untracked',
  };
}

bool _sha(String? value, int length) =>
    value != null &&
    value.length == length &&
    RegExp(r'^[0-9a-f]+$').hasMatch(value);

bool _identity(Object? value) =>
    value is String &&
    value.isNotEmpty &&
    utf8.encode(value).length <= 256 &&
    !value.runes.any((rune) => rune < 32 || (rune >= 127 && rune <= 159));

/// Exact commits or a declared working-tree area. No patch, cwd, prompt,
/// executable, model override or user-supplied line coordinates.
class MobileCommittedAiReviewSelection {
  const MobileCommittedAiReviewSelection({
    required this.workspaceId,
    required this.baseCommit,
    required this.targetCommit,
    required this.kind,
    this.relativePath,
    this.includeBranches = false,
    this.selectedTag,
  }) : workingTreeArea = null;

  const MobileCommittedAiReviewSelection.workingTree({
    required this.workspaceId,
    required MobileReadingDiffArea area,
    this.relativePath,
  }) : workingTreeArea = area,
       baseCommit = null,
       targetCommit = null,
       includeBranches = false,
       selectedTag = null,
       kind = MobileCommittedAiReviewKind.readingDiff;

  final String workspaceId;
  final String? baseCommit, targetCommit, relativePath;
  final MobileReadingDiffArea? workingTreeArea;
  final MobileCommittedAiReviewKind kind;
  final bool includeBranches;
  final MobileGitSelectedTag? selectedTag;

  Map<String, Object?> toPayload() {
    if (!_identity(workspaceId) ||
        (workingTreeArea == null &&
            (!_sha(targetCommit, 40) ||
                (baseCommit != null && !_sha(baseCommit, 40)) ||
                targetCommit == baseCommit)) ||
        (relativePath != null && !mobileNavigationPath(relativePath))) {
      throw const FormatException('Invalid committed AI review selection.');
    }
    final tag = selectedTag;
    if (tag != null) {
      MobileGitSelectedTag.fromJson(tag.toJson());
      if (tag.name.trim() != tag.name ||
          tag.name.startsWith('-') ||
          tag.name.runes.any(
            (rune) => rune < 32 || (rune >= 127 && rune <= 159),
          )) {
        throw const FormatException('Invalid selected Git tag.');
      }
    }
    return {
      'workspaceId': workspaceId,
      'baseCommit': baseCommit,
      'targetCommit': targetCommit,
      'relativePath': relativePath,
      'includeBranches': includeBranches,
      if (tag != null) 'selectedTag': tag.toJson(),
      if (workingTreeArea != null) 'workingTreeArea': workingTreeArea!.name,
      'kind': kind.name,
    };
  }
}

/// Metadata only; preparing a review does not contact an AI provider.
/// The Host will later revalidate this exact digest before generation.
typedef MobileReadingDiffAreaPreparation = ({
  MobileReadingDiffArea area,
  int fileCount,
  int rawBytes,
  int chunkCount,
});

class MobileCommittedAiReviewPreparation {
  const MobileCommittedAiReviewPreparation._({
    required this.selection,
    required this.instanceId,
    required this.diffSha256,
    required this.reviewToken,
    required this.rawBytes,
    required this.fileCount,
    required this.chunkCount,
    required this.skippedChunks,
    required this.agent,
    required this.model,
    required this.reasoning,
    required this.timeoutSeconds,
    required this.areas,
  });

  final MobileCommittedAiReviewSelection selection;
  final String instanceId, diffSha256, reviewToken, agent, model;
  final String? reasoning;
  final int rawBytes, fileCount, chunkCount, skippedChunks, timeoutSeconds;
  final List<MobileReadingDiffAreaPreparation> areas;

  factory MobileCommittedAiReviewPreparation.parse(
    Map<String, Object?> value,
    MobileCommittedAiReviewSelection selection,
  ) {
    selection.toPayload();
    final keys = {
      'workspaceId',
      'instanceId',
      'baseCommit',
      'targetCommit',
      'relativePath',
      'includeBranches',
      'selectedTag',
      'kind',
      'diffSha256',
      'reviewToken',
      'rawBytes',
      'fileCount',
      'chunkCount',
      'skippedChunks',
      'agent',
      'model',
      'reasoning',
      'timeoutSeconds',
      if (selection.workingTreeArea != null) ...{'workingTreeArea', 'areas'},
    };
    if (value.length != keys.length ||
        !value.keys.every(keys.contains) ||
        value['workspaceId'] != selection.workspaceId ||
        value['baseCommit'] != selection.baseCommit ||
        value['targetCommit'] != selection.targetCommit ||
        value['relativePath'] != selection.relativePath ||
        value['includeBranches'] != selection.includeBranches ||
        value['kind'] != selection.kind.name ||
        value['workingTreeArea'] != selection.workingTreeArea?.name ||
        !_identity(value['instanceId'])) {
      throw const FormatException('Committed AI review scope differs.');
    }
    final rawTag = value['selectedTag'];
    if (rawTag != null && rawTag is! Map) {
      throw const FormatException('Invalid selected Git tag receipt.');
    }
    final tag = rawTag == null
        ? null
        : MobileGitSelectedTag.fromJson(
            Map<String, Object?>.from(rawTag as Map),
          );
    if (!sameMobileGitTag(tag, selection.selectedTag)) {
      throw const FormatException('Committed AI review tag differs.');
    }
    final digest = value['diffSha256'];
    final token = value['reviewToken'];
    final bytes = value['rawBytes'];
    final files = value['fileCount'];
    final chunks = value['chunkCount'];
    final skipped = value['skippedChunks'];
    final timeout = value['timeoutSeconds'];
    final agent = value['agent'];
    final model = value['model'];
    final reasoning = value['reasoning'];
    if (digest is! String ||
        !_sha(digest, 64) ||
        token is! String ||
        !_sha(token, 64) ||
        bytes is! int ||
        bytes <= 0 ||
        bytes > 4 * 1024 * 1024 ||
        files is! int ||
        files <= 0 ||
        files > 200 ||
        chunks is! int ||
        chunks <= 0 ||
        chunks > 64 ||
        skipped is! int ||
        skipped < 0 ||
        chunks + skipped > 64 ||
        (selection.kind == MobileCommittedAiReviewKind.readingDiff &&
            skipped != 0) ||
        timeout is! int ||
        timeout < 10 ||
        timeout > 600 ||
        agent is! String ||
        !const {
          'codex',
          'claude',
          'pi',
          'copilot',
          'grok',
          'vibe',
        }.contains(agent) ||
        model is! String ||
        (model.isEmpty && agent != 'pi' && agent != 'vibe') ||
        model.startsWith('-') ||
        model.length > 256 ||
        !RegExp(r'^[a-zA-Z0-9._:/@+\-]*$').hasMatch(model) ||
        (reasoning != null &&
            !const {
              'off',
              'on',
              'none',
              'minimal',
              'low',
              'medium',
              'high',
              'xhigh',
              'max',
              'default',
            }.contains(reasoning))) {
      throw const FormatException('Invalid committed AI review preparation.');
    }
    final areas = <MobileReadingDiffAreaPreparation>[];
    if (selection.workingTreeArea case final selected?) {
      final rawAreas = value['areas'];
      if (rawAreas is! List || rawAreas.isEmpty || rawAreas.length > 3) {
        throw const FormatException('Invalid working-tree review areas.');
      }
      for (final raw in rawAreas) {
        final item = _map(raw);
        final area = MobileReadingDiffArea.values
            .where((area) => area.name == item['area'])
            .firstOrNull;
        final count = item['fileCount'];
        final size = item['rawBytes'];
        final parts = item['chunkCount'];
        if (!_keys(item, {'area', 'fileCount', 'rawBytes', 'chunkCount'}) ||
            area == null ||
            area == MobileReadingDiffArea.all ||
            (selected != MobileReadingDiffArea.all && selected != area) ||
            (areas.isNotEmpty && areas.last.area.index >= area.index) ||
            count is! int ||
            count <= 0 ||
            count > files ||
            size is! int ||
            size <= 0 ||
            size > bytes ||
            parts is! int ||
            parts <= 0 ||
            parts > chunks) {
          throw const FormatException('Invalid working-tree review area.');
        }
        areas.add((
          area: area,
          fileCount: count,
          rawBytes: size,
          chunkCount: parts,
        ));
      }
      if (areas.fold(0, (sum, area) => sum + area.fileCount) != files ||
          areas.fold(0, (sum, area) => sum + area.rawBytes) != bytes ||
          areas.fold(0, (sum, area) => sum + area.chunkCount) != chunks) {
        throw const FormatException(
          'Working-tree review areas are incomplete.',
        );
      }
    }
    return MobileCommittedAiReviewPreparation._(
      selection: selection,
      instanceId: value['instanceId'] as String,
      diffSha256: digest,
      reviewToken: token,
      rawBytes: bytes,
      fileCount: files,
      chunkCount: chunks,
      skippedChunks: skipped,
      agent: agent,
      model: model,
      reasoning: reasoning as String?,
      timeoutSeconds: timeout,
      areas: List.unmodifiable(areas),
    );
  }

  bool matches(MobileCommittedAiReviewPreparation other) =>
      jsonEncode(selection.toPayload()) ==
          jsonEncode(other.selection.toPayload()) &&
      instanceId == other.instanceId &&
      diffSha256 == other.diffSha256 &&
      reviewToken == other.reviewToken &&
      rawBytes == other.rawBytes &&
      fileCount == other.fileCount &&
      chunkCount == other.chunkCount &&
      skippedChunks == other.skippedChunks &&
      agent == other.agent &&
      model == other.model &&
      reasoning == other.reasoning &&
      areas.length == other.areas.length &&
      List.generate(
        areas.length,
        (index) => areas[index] == other.areas[index],
      ).every((same) => same) &&
      timeoutSeconds == other.timeoutSeconds;
}

String newMobileCommittedAiReviewToken() => newMobileNavigationToken();

bool validMobileCommittedAiReviewToken(String token) => RegExp(
  r'^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$',
).hasMatch(token);

enum MobileCommittedAiReviewPhase {
  idle,
  preparing,
  generating,
  repairing,
  combining,
  canceling,
}

class MobileCommittedAiReviewProgress {
  const MobileCommittedAiReviewProgress._({
    required this.phase,
    required this.active,
    required this.completedChunks,
    required this.totalChunks,
  });
  final MobileCommittedAiReviewPhase phase;
  final bool active;
  final int completedChunks, totalChunks;

  factory MobileCommittedAiReviewProgress.parse(
    Map<String, Object?> value,
    String token,
  ) {
    const keys = {
      'requestToken',
      'active',
      'phase',
      'completedChunks',
      'totalChunks',
    };
    final active = value['active'];
    final completed = value['completedChunks'];
    final total = value['totalChunks'];
    final phase = MobileCommittedAiReviewPhase.values
        .where((phase) => phase.name == value['phase'])
        .firstOrNull;
    if (!validMobileCommittedAiReviewToken(token) ||
        !_keys(value, keys) ||
        value['requestToken'] != token ||
        active is! bool ||
        phase == null ||
        completed is! int ||
        total is! int ||
        completed < 0 ||
        total < completed ||
        total > 64 ||
        (!active &&
            (phase != MobileCommittedAiReviewPhase.idle || total != 0)) ||
        (active && phase == MobileCommittedAiReviewPhase.idle) ||
        (phase == MobileCommittedAiReviewPhase.preparing && total != 0) ||
        (const {
              MobileCommittedAiReviewPhase.generating,
              MobileCommittedAiReviewPhase.repairing,
              MobileCommittedAiReviewPhase.combining,
            }.contains(phase) &&
            total == 0) ||
        (phase == MobileCommittedAiReviewPhase.combining &&
            completed != total)) {
      throw const FormatException('Invalid AI review progress receipt.');
    }
    return MobileCommittedAiReviewProgress._(
      phase: phase,
      active: active,
      completedChunks: completed,
      totalChunks: total,
    );
  }
}

bool _keys(Map<String, Object?> value, Set<String> keys) =>
    value.length == keys.length && value.keys.every(keys.contains);

Map<String, Object?> _map(Object? raw) {
  if (raw is! Map || !raw.keys.every((key) => key is String)) {
    throw const FormatException('Invalid AI review object.');
  }
  return Map<String, Object?>.from(raw);
}

String _text(Object? value, int limit, {bool empty = false}) {
  if (value is! String ||
      (!empty && value.trim().isEmpty) ||
      value.runes.length > limit ||
      value.runes.any(
        (rune) =>
            (rune < 32 && !const {9, 10, 13}.contains(rune)) ||
            (rune >= 127 && rune <= 159),
      )) {
    throw const FormatException('Invalid AI review text.');
  }
  return value;
}

enum MobileCodeReviewSeverity { critical, high, medium, low }

enum MobileCodeReviewSide { before, after }

class MobileCodeReviewFinding {
  const MobileCodeReviewFinding._({
    required this.severity,
    required this.path,
    required this.row,
    required this.line,
    required this.side,
    required this.evidence,
    required this.title,
    required this.explanation,
    required this.suggestion,
  });
  final MobileCodeReviewSeverity severity;
  final MobileCodeReviewSide side;
  final String path, evidence, title, explanation, suggestion;
  final int row, line;

  factory MobileCodeReviewFinding.parse(
    Object? raw,
    MobileCommittedAiReviewSelection selection,
  ) {
    final value = _map(raw);
    final anchor = _map(value['anchor']);
    final severity = MobileCodeReviewSeverity.values
        .where((v) => v.name == value['severity'])
        .firstOrNull;
    final side = MobileCodeReviewSide.values
        .where((v) => v.name == anchor['side'])
        .firstOrNull;
    final path = anchor['path'];
    final row = anchor['row'];
    final line = anchor['line'];
    if (!_keys(value, {
          'severity',
          'anchor',
          'title',
          'explanation',
          'suggestion',
        }) ||
        !_keys(anchor, {'path', 'row', 'line', 'side', 'evidence'}) ||
        severity == null ||
        side == null ||
        path is! String ||
        !mobileNavigationPath(path) ||
        (selection.relativePath != null && path != selection.relativePath) ||
        row is! int ||
        row <= 0 ||
        row > 100000 ||
        line is! int ||
        line <= 0 ||
        line > 0xffffffff) {
      throw const FormatException('Invalid grounded Code Review finding.');
    }
    return MobileCodeReviewFinding._(
      severity: severity,
      path: path,
      row: row,
      line: line,
      side: side,
      evidence: _text(
        anchor['evidence'],
        maxMobileCommittedAiReviewResultBytes,
        empty: true,
      ),
      title: _text(value['title'], 240),
      explanation: _text(value['explanation'], 4000),
      suggestion: _text(value['suggestion'], 2000),
    );
  }
}

sealed class MobileCommittedAiReviewResult {
  const MobileCommittedAiReviewResult(this.preparation);
  final MobileCommittedAiReviewPreparation preparation;

  factory MobileCommittedAiReviewResult.parse(
    Map<String, Object?> receipt,
    MobileCommittedAiReviewPreparation expected,
    String requestToken,
  ) {
    if (!validMobileCommittedAiReviewToken(requestToken) ||
        !_keys(receipt, {'requestToken', 'preparation', 'result'}) ||
        receipt['requestToken'] != requestToken) {
      throw const FormatException('AI review response token differs.');
    }
    final preparation = MobileCommittedAiReviewPreparation.parse(
      _map(receipt['preparation']),
      expected.selection,
    );
    if (!expected.matches(preparation)) {
      throw const FormatException('AI review preparation changed.');
    }
    final result = _map(receipt['result']);
    if (utf8.encode(jsonEncode(result)).length >
        maxMobileCommittedAiReviewResultBytes) {
      throw const FormatException('AI review result exceeds the mobile limit.');
    }
    if (expected.selection.kind == MobileCommittedAiReviewKind.readingDiff) {
      final changed = result['changedLines'];
      final retained = result['retainedChangedLines'];
      if (changed is! int ||
          retained is! int ||
          retained < 0 ||
          changed < retained ||
          changed > 100000) {
        throw const FormatException('Invalid Reading Diff result.');
      }
      if (expected.selection.workingTreeArea != null) {
        final sections = result['sections'];
        if (!_keys(result, {
              'sections',
              'changedLines',
              'retainedChangedLines',
            }) ||
            sections is! List ||
            sections.length != preparation.areas.length) {
          throw const FormatException('Incomplete working-tree Reading Diff.');
        }
        final parsed = <MobileWorkingTreeReadingSection>[];
        for (var index = 0; index < sections.length; index++) {
          final section = _map(sections[index]);
          final area = preparation.areas[index].area;
          final sourceCount = section['changedLines'];
          final retainedCount = section['retainedChangedLines'];
          if (!_keys(section, {
                'area',
                'summary',
                'readingDiff',
                'changedLines',
                'retainedChangedLines',
              }) ||
              section['area'] != area.name ||
              sourceCount is! int ||
              retainedCount is! int ||
              retainedCount < 0 ||
              sourceCount < retainedCount ||
              sourceCount > changed) {
            throw const FormatException(
              'Invalid working-tree Reading Diff section.',
            );
          }
          parsed.add((
            area: area,
            summary: _text(section['summary'], 64 * 501),
            readingDiff: _text(
              section['readingDiff'],
              maxMobileCommittedAiReviewResultBytes,
              empty: true,
            ),
            changedLines: sourceCount,
            retainedChangedLines: retainedCount,
          ));
        }
        if (parsed.fold(0, (sum, section) => sum + section.changedLines) !=
                changed ||
            parsed.fold(
                  0,
                  (sum, section) => sum + section.retainedChangedLines,
                ) !=
                retained) {
          throw const FormatException(
            'Working-tree Reading Diff counts differ.',
          );
        }
        return MobileWorkingTreeReadingDiffResult._(
          preparation,
          sections: List.unmodifiable(parsed),
          changedLines: changed,
          retainedChangedLines: retained,
        );
      }
      if (!_keys(result, {
        'summary',
        'readingDiff',
        'changedLines',
        'retainedChangedLines',
      })) {
        throw const FormatException('Invalid Reading Diff result.');
      }
      return MobileReadingDiffResult._(
        preparation,
        summary: _text(result['summary'], 64 * 501),
        readingDiff: _text(
          result['readingDiff'],
          maxMobileCommittedAiReviewResultBytes,
          empty: true,
        ),
        changedLines: changed,
        retainedChangedLines: retained,
      );
    }
    final summaries = result['summaries'];
    final findings = result['findings'];
    final skipped = result['skippedChunks'];
    if (!_keys(result, {'summaries', 'findings', 'skippedChunks'}) ||
        summaries is! List ||
        summaries.length != preparation.chunkCount ||
        findings is! List ||
        findings.length > 50 * preparation.chunkCount ||
        skipped != preparation.skippedChunks) {
      throw const FormatException('Incomplete Code Review result.');
    }
    final parsed = findings
        .map(
          (value) =>
              MobileCodeReviewFinding.parse(value, preparation.selection),
        )
        .toList();
    final seen = <(String, MobileCodeReviewSide, int, String)>{};
    for (var index = 0; index < parsed.length; index++) {
      final finding = parsed[index];
      if (!seen.add((
            finding.path,
            finding.side,
            finding.line,
            finding.title,
          )) ||
          (index > 0 &&
              parsed[index - 1].severity.index > finding.severity.index)) {
        throw const FormatException(
          'Invalid Code Review finding order or duplicate.',
        );
      }
    }
    return MobileCodeReviewResult._(
      preparation,
      summaries: List.unmodifiable(
        summaries.map((value) => _text(value, 2000)),
      ),
      findings: List.unmodifiable(parsed),
      skippedChunks: preparation.skippedChunks,
    );
  }
}

final class MobileReadingDiffResult extends MobileCommittedAiReviewResult {
  const MobileReadingDiffResult._(
    super.preparation, {
    required this.summary,
    required this.readingDiff,
    required this.changedLines,
    required this.retainedChangedLines,
  });
  final String summary, readingDiff;
  final int changedLines, retainedChangedLines;
}

typedef MobileWorkingTreeReadingSection = ({
  MobileReadingDiffArea area,
  String summary,
  String readingDiff,
  int changedLines,
  int retainedChangedLines,
});

final class MobileWorkingTreeReadingDiffResult
    extends MobileCommittedAiReviewResult {
  const MobileWorkingTreeReadingDiffResult._(
    super.preparation, {
    required this.sections,
    required this.changedLines,
    required this.retainedChangedLines,
  });
  final List<MobileWorkingTreeReadingSection> sections;
  final int changedLines, retainedChangedLines;
}

final class MobileCodeReviewResult extends MobileCommittedAiReviewResult {
  const MobileCodeReviewResult._(
    super.preparation, {
    required this.summaries,
    required this.findings,
    required this.skippedChunks,
  });
  final List<String> summaries;
  final List<MobileCodeReviewFinding> findings;
  final int skippedChunks;
}

abstract interface class MobileCommittedAiReviewClient {
  bool get supportsCommittedAiReviewPreparation;
  bool get supportsCommittedAiReview;

  Future<MobileCommittedAiReviewPreparation> prepareCommittedAiReview(
    MobileCommittedAiReviewSelection selection,
  );
  Future<MobileCommittedAiReviewResult> generateCommittedAiReview(
    MobileCommittedAiReviewPreparation preparation, {
    required String requestToken,
    required bool confirmed,
  });
  Future<MobileCommittedAiReviewProgress> committedAiReviewProgress(
    String requestToken,
  );
  Future<bool> cancelCommittedAiReview(String requestToken);
}
