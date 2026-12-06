import 'dart:convert';

import 'package:alera_mobile/src/core/json_payload_fields.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_git_file_history.dart';

const mobileWorkspaceGitBlameCapability = 'mobileWorkspaceGitBlameV1';
const mobileGitBlamePageSize = 60;
const mobileGitBlameMaxLines = 10000;

enum MobileGitBlameVersion { saved, head }

bool _digest(Object? value) =>
    value is String && RegExp(r'^[0-9a-f]{64}$').hasMatch(value);

class MobileGitBlameCursor {
  const MobileGitBlameCursor({required this.offset, required this.fingerprint});

  factory MobileGitBlameCursor.fromJson(Map<String, Object?> json) {
    final offset = json['offset'];
    final fingerprint = json['fingerprint'];
    if (offset is! int ||
        offset <= 0 ||
        offset >= mobileGitBlameMaxLines ||
        !_digest(fingerprint)) {
      throw const FormatException('Invalid blame cursor.');
    }
    return MobileGitBlameCursor(
      offset: offset,
      fingerprint: fingerprint as String,
    );
  }

  final int offset;
  final String fingerprint;
  Map<String, Object?> toJson() => {
    'offset': offset,
    'fingerprint': fingerprint,
  };
}

class MobileGitBlameLine {
  const MobileGitBlameLine({
    required this.line,
    required this.text,
    required this.textTruncated,
    this.commitId,
    this.author,
    this.summary,
    this.timestamp,
    this.originPath,
    this.originLine,
    this.boundary = false,
  });

  factory MobileGitBlameLine.fromJson(Map<String, Object?> json) {
    final line = json['line'];
    final text = json['text'];
    final id = json['commitId'];
    final author = json['author'];
    final summary = json['summary'];
    final timestamp = json['timestamp'];
    final origin = json['originPath'];
    final originLine = json['originLine'];
    final boundary = json['boundary'];
    if (line is! int ||
        line <= 0 ||
        line > mobileGitBlameMaxLines ||
        text is! String ||
        text.runes.length > 400 ||
        text.contains('\n') ||
        json['textTruncated'] is! bool ||
        boundary is! bool ||
        (id == null
            ? author != null ||
                  summary != null ||
                  timestamp != null ||
                  origin != null ||
                  originLine != null ||
                  boundary
            : id is! String ||
                  !MobileGitCommitPreview.validOid(id) ||
                  id == '0' * 40 ||
                  author is! String ||
                  author.runes.length > 96 ||
                  summary is! String ||
                  summary.runes.length > 160 ||
                  timestamp is! int ||
                  ((origin == null) != (originLine == null)) ||
                  (origin != null &&
                      (origin is! String ||
                          utf8.encode(origin).length > 1024 ||
                          !isMobileGitFileHistoryPath(origin) ||
                          originLine is! int ||
                          originLine <= 0)))) {
      throw const FormatException('Invalid blame attribution.');
    }
    return MobileGitBlameLine(
      line: line,
      text: text,
      textTruncated: json['textTruncated'] as bool,
      commitId: id as String?,
      author: author as String?,
      summary: summary as String?,
      timestamp: timestamp as int?,
      originPath: origin as String?,
      originLine: originLine as int?,
      boundary: boundary,
    );
  }

  final int line;
  final String text;
  final bool textTruncated;
  final String? commitId;
  final String? author;
  final String? summary;
  final int? timestamp;
  final String? originPath;
  final int? originLine;
  final bool boundary;

  bool get committed => commitId != null;
  bool get canOpenCommit => committed && originPath != null;
}

class MobileGitBlamePage {
  const MobileGitBlamePage({
    required this.workspaceId,
    required this.instanceId,
    required this.relativePath,
    required this.version,
    required this.headOid,
    required this.snapshotSha256,
    required this.totalLines,
    required this.lines,
    this.nextCursor,
  });

  factory MobileGitBlamePage.fromJson(
    Map<String, Object?> json, {
    required String workspaceId,
    required String relativePath,
    required MobileGitBlameVersion version,
    MobileGitBlameCursor? cursor,
  }) {
    final instance = json.requiredString('instanceId');
    final head = json.requiredString('headOid');
    final hash = json['snapshotSha256'];
    final total = json['totalLines'];
    final raw = json['lines'];
    final offset = cursor?.offset ?? 0;
    if (json['mode'] != 'lines' ||
        json['workspaceId'] != workspaceId ||
        json['relativePath'] != relativePath ||
        json['version'] != version.name ||
        !isMobileGitFileHistoryPath(relativePath) ||
        instance.isEmpty ||
        !MobileGitCommitPreview.validOid(head) ||
        head == '0' * 40 ||
        !_digest(hash) ||
        total is! int ||
        total < 0 ||
        total > mobileGitBlameMaxLines ||
        raw is! List ||
        raw.length > mobileGitBlamePageSize ||
        offset > total ||
        offset + raw.length > total ||
        (offset < total && raw.isEmpty)) {
      throw const FormatException('Invalid blame page.');
    }
    final lines = [
      for (final item in raw) MobileGitBlameLine.fromJson(asJsonMap(item)),
    ];
    for (var i = 0; i < lines.length; i++) {
      if (lines[i].line != offset + i + 1 ||
          (version == MobileGitBlameVersion.head && !lines[i].committed)) {
        throw const FormatException('Invalid blame line numbering.');
      }
    }
    final next = json['nextCursor'] == null
        ? null
        : MobileGitBlameCursor.fromJson(asJsonMap(json['nextCursor']));
    if ((offset + lines.length < total) != (next != null) ||
        (next != null &&
            (next.offset != offset + lines.length ||
                (cursor != null && next.fingerprint != cursor.fingerprint)))) {
      throw const FormatException('Inconsistent blame pagination.');
    }
    return MobileGitBlamePage(
      workspaceId: workspaceId,
      instanceId: instance,
      relativePath: relativePath,
      version: version,
      headOid: head,
      snapshotSha256: hash as String,
      totalLines: total,
      lines: List.unmodifiable(lines),
      nextCursor: next,
    );
  }

  final String workspaceId;
  final String instanceId;
  final String relativePath;
  final MobileGitBlameVersion version;
  final String headOid;
  final String snapshotSha256;
  final int totalLines;
  final List<MobileGitBlameLine> lines;
  final MobileGitBlameCursor? nextCursor;

  MobileGitBlamePage append(MobileGitBlamePage page) {
    final offset = nextCursor?.offset;
    if (offset == null ||
        offset != lines.length ||
        page.workspaceId != workspaceId ||
        page.instanceId != instanceId ||
        page.relativePath != relativePath ||
        page.version != version ||
        page.headOid != headOid ||
        page.snapshotSha256 != snapshotSha256 ||
        page.totalLines != totalLines ||
        page.lines.isEmpty ||
        page.lines.first.line != offset + 1 ||
        page.lines.last.line != offset + page.lines.length ||
        offset + page.lines.length > totalLines ||
        (offset + page.lines.length < totalLines) !=
            (page.nextCursor != null) ||
        (page.nextCursor != null &&
            (page.nextCursor!.offset != offset + page.lines.length ||
                page.nextCursor!.fingerprint != nextCursor!.fingerprint))) {
      throw StateError('File or HEAD changed. Refresh blame.');
    }
    return MobileGitBlamePage(
      workspaceId: workspaceId,
      instanceId: instanceId,
      relativePath: relativePath,
      version: version,
      headOid: headOid,
      snapshotSha256: snapshotSha256,
      totalLines: totalLines,
      lines: List.unmodifiable([...lines, ...page.lines]),
      nextCursor: page.nextCursor,
    );
  }
}

MobileGitFileHistoryEntry decodeMobileGitBlameCommit(
  Map<String, Object?> json,
  MobileGitBlamePage page,
  MobileGitBlameLine line,
) {
  if (!line.canOpenCommit ||
      !page.lines.contains(line) ||
      json['mode'] != 'commit' ||
      json['workspaceId'] != page.workspaceId ||
      json['instanceId'] != page.instanceId ||
      json['relativePath'] != page.relativePath ||
      json['headOid'] != page.headOid ||
      json['originPath'] != line.originPath) {
    throw const FormatException('Blame commit scope changed.');
  }
  final entry = MobileGitFileHistoryEntry.fromJson(asJsonMap(json['entry']));
  if (entry.commit.id != line.commitId) {
    throw const FormatException('Blame commit identity changed.');
  }
  return entry;
}

abstract interface class MobileWorkspaceGitBlameClient {
  bool get supportsWorkspaceGitBlame;
  Future<MobileGitBlamePage> loadWorkspaceGitBlame(
    String workspaceId, {
    required String relativePath,
    required MobileGitBlameVersion version,
    MobileGitBlameCursor? cursor,
  });
  Future<MobileGitFileHistoryEntry> loadWorkspaceGitBlameCommit(
    MobileGitBlamePage page,
    MobileGitBlameLine line,
  );
}
