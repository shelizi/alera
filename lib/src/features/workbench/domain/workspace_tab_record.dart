import 'package:dart_mappable/dart_mappable.dart';
import 'package:alera/src/features/workbench/domain/web_preview_target.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';

part 'workspace_tab_record.mapper.dart';

@MappableEnum()
enum WorkspaceTabKind(this.key) {
  terminal('terminal'),
  editor('editor'),
  markdownViewer('markdownViewer'),
  pdf('pdf'),
  gitDiff('gitDiff'),
  gitHistory('gitHistory'),
  webPreview('webPreview');

  final String key;

  static WorkspaceTabKind fromJson(Object? value) {
    return tryParse(value) ??
        (throw StateError(
          value == null
              ? 'Workspace tab record has invalid kind'
              : value is! String
              ? 'Workspace tab record has invalid kind'
              : 'Workspace tab record has unknown kind "$value"',
        ));
  }

  static WorkspaceTabKind? tryParse(Object? value) {
    if (value == null) {
      return WorkspaceTabKind.terminal;
    }
    if (value is! String) {
      return null;
    }
    for (final kind in WorkspaceTabKind.values) {
      if (kind.key == value) {
        return kind;
      }
    }
    return null;
  }
}

const String workspaceTabManualTitlePayloadKey = 'manualTitle';
const String workspaceTabTerminalSessionIdPayloadKey = 'terminalSessionId';
const String workspaceTabInitialCommandPayloadKey = 'initialCommand';
const String workspaceTabInitialCommandOncePayloadKey = 'initialCommandOnce';
const String workspaceTabInitialManagedAgentLaunchPayloadKey =
    'initialManagedAgentLaunch';
const String workspaceTabSpawnOnCreatePayloadKey = 'spawnOnCreate';
const String workspaceTabAutoCloseOnSuccessPayloadKey = 'autoCloseOnSuccess';
const String workspaceTabTerminalPulsePayloadKey = 'terminalPulse';
const String workspaceTabFilePathPayloadKey = 'filePath';
const String workspaceTabUntitledPayloadKey = 'untitled';
const String workspaceTabExternalFilePathPayloadKey = 'externalFilePath';

/// Set on a file from outside the project that the user dropped on Alera.
/// Agents and remote clients may not read such a file through its tab.
const String workspaceTabPrivateFilePayloadKey = 'privateFile';
const String workspaceTabFileRolePayloadKey = 'fileRole';
const String workspaceTabFileRoleMermanPreview = 'mermanPreview';
const String workspaceTabPreviewPayloadKey = 'preview';
const String workspaceTabPinnedPayloadKey = 'pinned';
const String workspaceTabMarkdownFragmentPayloadKey = 'markdownFragment';
const String workspaceTabGitDiffScopePayloadKey = 'gitDiffScope';
const String workspaceTabGitDiffAreaPayloadKey = 'gitDiffArea';
const String workspaceTabGitDiffRootPayloadKey = 'gitDiffRoot';
const String workspaceTabGitDiffSourcePayloadKey = 'gitDiffSource';
const String workspaceTabGitDiffCommitOidPayloadKey = 'gitDiffCommitOid';
const String workspaceTabGitDiffParentOidPayloadKey = 'gitDiffParentOid';
const String workspaceTabGitDiffCompareRefPayloadKey = 'gitDiffCompareRef';
const String workspaceTabGitDiffCommitSubjectPayloadKey =
    'gitDiffCommitSubject';
const String workspaceTabGitDiffCommitMessagePayloadKey =
    'gitDiffCommitMessage';
const String workspaceTabGitDiffPullRequestNumberPayloadKey =
    'gitDiffPullRequestNumber';
const String workspaceTabGitDiffHostedReviewRetentionIdPayloadKey =
    'gitDiffHostedReviewRetentionId';
const String workspaceTabGitDiffOldPathPayloadKey = 'gitDiffOldPath';
const String workspaceTabGitBranchCompareBaseRefPayloadKey =
    'gitBranchCompareBaseRef';
const String workspaceTabGitBranchCompareHeadRefPayloadKey =
    'gitBranchCompareHeadRef';
const String workspaceTabGitBranchCompareModePayloadKey =
    'gitBranchCompareMode';
const String workspaceTabGitHistoryFilePathPayloadKey = 'gitHistoryFilePath';
const String workspaceTabGitHistoryAllBranchesPayloadKey =
    'gitHistoryAllBranches';
const String workspaceTabGitHistorySelectedRefPayloadKey =
    'gitHistorySelectedRef';
const String workspaceTabGitHistoryFavoritesOnlyPayloadKey =
    'gitHistoryFavoritesOnly';
const String workspaceTabGitHistoryMergedBranchVisibilityPayloadKey =
    'gitHistoryMergedBranchVisibility';
const String workspaceTabGitHistoryMergedIntoRefPayloadKey =
    'gitHistoryMergedIntoRef';

enum WorkspaceGitDiffSource(this.key) {
  workingTree('workingTree'),
  fileRevision('fileRevision'),
  commit('commit'),
  pullRequest('pullRequest'),
  branchCompare('branchCompare');

  final String key;

  static WorkspaceGitDiffSource fromJson(Object? value) {
    if (value is! String) {
      return WorkspaceGitDiffSource.workingTree;
    }
    for (final source in WorkspaceGitDiffSource.values) {
      if (source.key == value) {
        return source;
      }
    }
    return WorkspaceGitDiffSource.workingTree;
  }
}

enum WorkspaceGitDiffScope(this.key) {
  file('file'),
  all('all'),
  fileAll('fileAll');

  final String key;

  static WorkspaceGitDiffScope? fromJson(Object? value) {
    if (value is! String) {
      return null;
    }
    for (final scope in WorkspaceGitDiffScope.values) {
      if (scope.key == value) {
        return scope;
      }
    }
    return null;
  }
}

enum WorkspaceGitHistoryMergedBranchVisibility(this.key) {
  showAll('showAll'),
  hideMergedNames('hideMergedNames'),
  hideMergedGraph('hideMergedGraph');

  final String key;

  static WorkspaceGitHistoryMergedBranchVisibility fromJson(Object? value) {
    if (value is String) {
      for (final visibility in values) {
        if (visibility.key == value) return visibility;
      }
    }
    return WorkspaceGitHistoryMergedBranchVisibility.showAll;
  }
}

bool isWorkspaceMarkdownFilePath(String path) =>
    path.toLowerCase().endsWith('.md');

@MappableClass()
class WorkspaceTabRecord({
  required this.id,
  required this.workspaceId,
  required this.title,
  required this.createdAt,
  required this.updatedAt,
  this.kind = WorkspaceTabKind.terminal,
  Map<String, Object?> payload = const <String, Object?>{},
}) with WorkspaceTabRecordMappable {
  this : payload = Map<String, Object?>.unmodifiableOf(payload);

  final String id;
  final String workspaceId;
  final WorkspaceTabKind kind;
  final String title;
  final DateTime createdAt;
  final DateTime updatedAt;
  final Map<String, Object?> payload;

  bool get hasManualTitle => payload[workspaceTabManualTitlePayloadKey] == true;

  String get terminalSessionId {
    final value = payload[workspaceTabTerminalSessionIdPayloadKey];
    return value is String && value.trim().isNotEmpty ? value : id;
  }

  /// Command written into the terminal after the shell starts, e.g. an agent
  /// CLI launched by an orchestration coordinator. Runs once for each newly
  /// created PTY, including a transparent remint after host recovery.
  String? get initialCommand =>
      _nonEmptyPayloadString(workspaceTabInitialCommandPayloadKey);

  /// Whether [initialCommand] is spent after the first delivery. The host drops
  /// it from the record once it is on its way, so a later PTY starts a clean
  /// shell. Agent tabs leave this off because they want the remint.
  bool get initialCommandOnce =>
      payload[workspaceTabInitialCommandOncePayloadKey] == true;

  /// Whether the terminal session should start as soon as the tab record
  /// appears, without waiting for the tab to become visible.
  bool get spawnOnCreate =>
      payload[workspaceTabSpawnOnCreatePayloadKey] == true;

  /// Whether a terminal whose one-shot command exits successfully should be
  /// removed automatically. Failed commands stay visible for inspection.
  bool get autoCloseOnSuccess =>
      payload[workspaceTabAutoCloseOnSuccessPayloadKey] == true;

  TerminalPulseConfiguration get terminalPulse =>
      TerminalPulseConfiguration.fromJson(
        payload[workspaceTabTerminalPulsePayloadKey],
      );

  String? get filePath {
    final value = payload[workspaceTabFilePathPayloadKey];
    return value is String && value.trim().isNotEmpty ? value : null;
  }

  bool get isUntitled =>
      kind == WorkspaceTabKind.editor &&
      payload[workspaceTabUntitledPayloadKey] == true;

  String? get externalFilePath =>
      _nonEmptyPayloadString(workspaceTabExternalFilePathPayloadKey);

  bool get isPrivateFile => payload[workspaceTabPrivateFilePayloadKey] == true;

  bool get isMermanPreview {
    return payload[workspaceTabFileRolePayloadKey] ==
        workspaceTabFileRoleMermanPreview;
  }

  /// Preview tabs stay replaceable until they are kept open.
  bool get isPreview => payload[workspaceTabPreviewPayloadKey] == true;

  /// Null for every other kind, and for a preview whose content is not allowed.
  WebPreviewTarget? get webPreviewTarget => kind == WorkspaceTabKind.webPreview
      ? WebPreviewTarget.fromPayload(payload)
      : null;

  bool get isPinned => payload[workspaceTabPinnedPayloadKey] == true;

  String? get markdownFragment =>
      _nonEmptyPayloadString(workspaceTabMarkdownFragmentPayloadKey);

  bool get isFilePreviewSlot {
    if (!isPreview || isMermanPreview) {
      return false;
    }
    return switch (kind) {
      WorkspaceTabKind.editor ||
      WorkspaceTabKind.markdownViewer ||
      WorkspaceTabKind.pdf ||
      WorkspaceTabKind.gitDiff => true,
      WorkspaceTabKind.terminal ||
      WorkspaceTabKind.gitHistory ||
      WorkspaceTabKind.webPreview => false,
    };
  }

  WorkspaceGitDiffScope? get gitDiffScope => WorkspaceGitDiffScope.fromJson(
    payload[workspaceTabGitDiffScopePayloadKey],
  );

  WorkspaceGitDiffSource get gitDiffSource => WorkspaceGitDiffSource.fromJson(
    payload[workspaceTabGitDiffSourcePayloadKey],
  );

  String? get gitDiffRoot {
    final value = payload[workspaceTabGitDiffRootPayloadKey];
    return value is String && value.trim().isNotEmpty ? value : null;
  }

  GitChangeArea? get gitDiffArea {
    final value = payload[workspaceTabGitDiffAreaPayloadKey];
    if (value is! String) {
      return null;
    }
    for (final area in GitChangeArea.values) {
      if (area.key == value) {
        return area;
      }
    }
    return null;
  }

  String? get gitDiffCommitOid =>
      _nonEmptyPayloadString(workspaceTabGitDiffCommitOidPayloadKey);

  String? get gitDiffParentOid =>
      _nonEmptyPayloadString(workspaceTabGitDiffParentOidPayloadKey);

  String? get gitDiffCompareRef =>
      _nonEmptyPayloadString(workspaceTabGitDiffCompareRefPayloadKey);

  String? get gitDiffCommitSubject =>
      _nonEmptyPayloadString(workspaceTabGitDiffCommitSubjectPayloadKey);

  String? get gitDiffCommitMessage =>
      _nonEmptyPayloadString(workspaceTabGitDiffCommitMessagePayloadKey);

  int? get gitDiffPullRequestNumber {
    final value = payload[workspaceTabGitDiffPullRequestNumberPayloadKey];
    return value is int && value > 0 ? value : null;
  }

  String? get gitDiffHostedReviewRetentionId => _nonEmptyPayloadString(
    workspaceTabGitDiffHostedReviewRetentionIdPayloadKey,
  );

  String? get gitDiffOldPath =>
      _nonEmptyPayloadString(workspaceTabGitDiffOldPathPayloadKey);
  String? get gitBranchCompareBaseRef =>
      _nonEmptyPayloadString(workspaceTabGitBranchCompareBaseRefPayloadKey);

  String? get gitBranchCompareHeadRef =>
      _nonEmptyPayloadString(workspaceTabGitBranchCompareHeadRefPayloadKey);

  String? get gitBranchCompareMode =>
      _nonEmptyPayloadString(workspaceTabGitBranchCompareModePayloadKey);

  /// Whether a commit-graph tab walks every branch tip. Defaults on so tabs
  /// persisted before the toggle existed keep the all-branches view.
  String? get gitHistoryFilePath =>
      _nonEmptyPayloadString(workspaceTabGitHistoryFilePathPayloadKey);

  bool get gitHistoryAllBranches =>
      payload[workspaceTabGitHistoryAllBranchesPayloadKey] != false;

  bool get gitHistoryFavoritesOnly =>
      payload[workspaceTabGitHistoryFavoritesOnlyPayloadKey] == true;

  /// Optional branch/ref used as the commit-graph history root without
  /// checking that branch out. Null means use the repository's current branch.
  String? get gitHistorySelectedRef =>
      _nonEmptyPayloadString(workspaceTabGitHistorySelectedRefPayloadKey);

  WorkspaceGitHistoryMergedBranchVisibility
  get gitHistoryMergedBranchVisibility =>
      WorkspaceGitHistoryMergedBranchVisibility.fromJson(
        payload[workspaceTabGitHistoryMergedBranchVisibilityPayloadKey],
      );

  String? get gitHistoryMergedIntoRef =>
      _nonEmptyPayloadString(workspaceTabGitHistoryMergedIntoRefPayloadKey);

  String? _nonEmptyPayloadString(String key) {
    final value = payload[key];
    return value is String && value.trim().isNotEmpty ? value : null;
  }

  factory fromJson(Map<String, Object?> json) =>
      WorkspaceTabRecordMapper.fromMap(Map<String, dynamic>.from(json));
}

final class const TerminalPulseConfiguration({
  this.command = 'r',
  this.appendEnter = true,
  this.delayMilliseconds = 2000,
}) {
  factory fromJson(Object? value) {
    if (value is! Map) {
      return const TerminalPulseConfiguration();
    }
    final command = value['command'];
    final delayMilliseconds = value['delayMs'];
    return TerminalPulseConfiguration(
      command: command is String && command.isNotEmpty ? command : 'r',
      appendEnter: value['appendEnter'] != false,
      delayMilliseconds: delayMilliseconds is int && delayMilliseconds > 0
          ? delayMilliseconds
          : 2000,
    );
  }

  final String command;
  final bool appendEnter;
  final int delayMilliseconds;

  Map<String, Object?> toJson() => <String, Object?>{
    'command': command,
    'appendEnter': appendEnter,
    'delayMs': delayMilliseconds,
  };

  TerminalPulseConfiguration copyWith({
    String? command,
    bool? appendEnter,
    int? delayMilliseconds,
  }) => TerminalPulseConfiguration(
    command: command ?? this.command,
    appendEnter: appendEnter ?? this.appendEnter,
    delayMilliseconds: delayMilliseconds ?? this.delayMilliseconds,
  );

  @override
  bool operator ==(Object other) =>
      other is TerminalPulseConfiguration &&
      other.command == command &&
      other.appendEnter == appendEnter &&
      other.delayMilliseconds == delayMilliseconds;

  @override
  int get hashCode => Object.hash(command, appendEnter, delayMilliseconds);
}
