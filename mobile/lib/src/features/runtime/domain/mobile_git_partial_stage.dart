import 'dart:convert';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';

const mobileWorkspaceGitPartialStageCapability =
    'mobileWorkspaceGitPartialStageV1';
final _hash = RegExp(r'^[0-9a-f]{64}$');
final _oid = RegExp(r'^[0-9a-f]{40}$');

Never _invalid() =>
    throw const FormatException('Invalid partial Git staging receipt.');

final class MobileGitPartialStageSelection {
  MobileGitPartialStageSelection({
    required this.workspaceId,
    required this.relativePath,
    required this.area,
    required this.fullContext,
    required this.patchSha256,
    required this.anchorSide,
    required this.anchorLine,
    required this.anchorText,
    this.lineIndex,
  }) {
    if (workspaceId.isEmpty ||
        workspaceId.length > 1024 ||
        relativePath.isEmpty ||
        relativePath.length > 4096 ||
        (area != .unstaged && area != .staged) ||
        !_hash.hasMatch(patchSha256) ||
        anchorLine < 1 ||
        anchorLine > 1024 * 1024 ||
        utf8.encode(anchorText).length > 4096 ||
        anchorText.contains(RegExp(r'[\r\n\x00\ufffd]')) ||
        !(anchorSide == 'before' && anchorText.startsWith('-') ||
            anchorSide == 'after' && anchorText.startsWith('+')) ||
        (lineIndex != null && (lineIndex! < 0 || lineIndex! >= 128))) {
      throw const FormatException('Invalid partial Git selection.');
    }
  }
  final String workspaceId;
  final String relativePath;
  final MobileGitDiffArea area;
  final bool fullContext;
  final String patchSha256;
  final String anchorSide;
  final int anchorLine;
  final String anchorText;
  final int? lineIndex;
  bool get stage => area == .unstaged;

  Map<String, Object?> toJson() => {
    'workspaceId': workspaceId,
    'relativePath': relativePath,
    'area': area.name,
    'fullContext': fullContext,
    'patchSha256': patchSha256,
    'anchor': {'side': anchorSide, 'line': anchorLine, 'text': anchorText},
    'lineIndex': lineIndex,
  };
  bool matches(Object? value) {
    if (value is! Map ||
        value.length != 7 ||
        value['workspaceId'] != workspaceId ||
        value['relativePath'] != relativePath ||
        value['area'] != area.name ||
        value['fullContext'] != fullContext ||
        value['patchSha256'] != patchSha256 ||
        !value.containsKey('lineIndex') ||
        value['lineIndex'] != lineIndex) {
      return false;
    }
    final anchor = value['anchor'];
    return anchor is Map &&
        anchor.length == 3 &&
        anchor['side'] == anchorSide &&
        anchor['line'] == anchorLine &&
        anchor['text'] == anchorText;
  }

  MobileGitPartialStageSelection chooseLine(int index) =>
      MobileGitPartialStageSelection(
        workspaceId: workspaceId,
        relativePath: relativePath,
        area: area,
        fullContext: fullContext,
        patchSha256: patchSha256,
        anchorSide: anchorSide,
        anchorLine: anchorLine,
        anchorText: anchorText,
        lineIndex: index,
      );
}

typedef MobileGitPartialStageChoice = ({
  int index,
  String? before,
  String? after,
});

final class MobileGitPartialStageReview {
  MobileGitPartialStageReview._(
    this.selection,
    this.token,
    this.removedCount,
    this.addedCount,
    this.choices,
    this.candidateSha256,
  );
  final MobileGitPartialStageSelection selection;
  final String token;
  final int removedCount, addedCount;
  final List<MobileGitPartialStageChoice> choices;
  final String candidateSha256;

  factory MobileGitPartialStageReview.parse(
    Map<String, Object?> value,
    MobileGitPartialStageSelection selection,
  ) {
    final token = value['token'], candidate = value['candidateSha256'];
    final removed = value['removedCount'], added = value['addedCount'];
    final raw = value['choices'];
    if (value.length != 6 ||
        !selection.matches(value['selection']) ||
        token is! String ||
        !_hash.hasMatch(token) ||
        candidate is! String ||
        !_hash.hasMatch(candidate) ||
        removed is! int ||
        removed < 0 ||
        removed > 262144 ||
        added is! int ||
        added < 0 ||
        added > 262144 ||
        removed + added == 0 ||
        raw is! List ||
        raw.length > 128) {
      _invalid();
    }
    final count = removed > added ? removed : added;
    if (raw.isNotEmpty &&
        (raw.length != count ||
            (removed != 0 && added != 0 && removed != added))) {
      _invalid();
    }
    final choices = <MobileGitPartialStageChoice>[];
    var bytes = 0;
    for (final item in raw) {
      if (item is! Map ||
          item.length != 3 ||
          item['index'] != choices.length ||
          !item.containsKey('before') ||
          !item.containsKey('after')) {
        _invalid();
      }
      final before = item['before'], after = item['after'];
      if ((removed == 0 ? before != null : before is! String) ||
          (added == 0 ? after != null : after is! String)) {
        _invalid();
      }
      for (final line in [before, after]) {
        if (line is String) {
          final size = utf8.encode(line).length;
          if (size > 4096 || line.contains(RegExp(r'[\r\n\x00]'))) _invalid();
          bytes += size;
        }
      }
      if (bytes > 65536) _invalid();
      choices.add((
        index: choices.length,
        before: before as String?,
        after: after as String?,
      ));
    }
    if (selection.lineIndex case final index?) {
      if (index >= choices.length) _invalid();
    }
    return MobileGitPartialStageReview._(
      selection,
      token,
      removed,
      added,
      List.unmodifiable(choices),
      candidate,
    );
  }

  String validateApplied(Map<String, Object?> receipt) {
    final oid = receipt['indexBlobOid'];
    if (receipt.length != 4 ||
        !selection.matches(receipt['selection']) ||
        receipt['token'] != token ||
        receipt['applied'] != true ||
        oid is! String ||
        !_oid.hasMatch(oid)) {
      _invalid();
    }
    return oid;
  }
}

abstract interface class MobileGitPartialStageClient {
  bool get supportsWorkspaceGitPartialStage;
  Future<MobileGitPartialStageReview> reviewPartialStage(
    MobileGitPartialStageSelection selection,
  );
  Future<String> applyPartialStage(
    MobileGitPartialStageReview review, {
    required bool confirmed,
  });
}
