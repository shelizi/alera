/// A reviewed integration snapshot. The same complete snapshot is sent back
/// to Host for every mutation; no ref expressions or executable arguments.
const mobileWorkspaceGitIntegrateCapability = 'mobileWorkspaceGitIntegrateV1';

enum MobileGitIntegrationAction {
  merge,
  rebase,
  cherryPick,
  resolve,
  finishMerge,
  abortMerge,
}

bool _hex(Object? value, int length) =>
    value is String &&
    value.length == length &&
    RegExp(r'^[0-9a-f]+$').hasMatch(value);

String _required(Map<String, Object?> json, String key) {
  final value = json[key];
  if (value is! String || value.isEmpty) throw FormatException('Invalid $key');
  return value;
}

Map<String, Object?> _object(Object? value) {
  if (value is! Map) {
    throw const FormatException('Invalid Git integration response');
  }
  return Map<String, Object?>.from(value);
}

List<String> _strings(Object? value, int maximum) {
  if (value is! List ||
      value.length > maximum ||
      value.any((item) => item is! String || item.isEmpty) ||
      value.toSet().length != value.length) {
    throw const FormatException('Invalid Git integration list');
  }
  return List<String>.unmodifiable(value.cast<String>());
}

class MobileGitIntegrationSnapshot {
  MobileGitIntegrationSnapshot.fromJson(Map<String, Object?> json)
    : branch = _required(json, 'branch'),
      headOid = _required(json, 'headOid'),
      state = _required(json, 'state'),
      indexFingerprint = _required(json, 'indexFingerprint'),
      mergeHeads = _strings(json['mergeHeads'], 8),
      conflicts = _strings(json['conflicts'], 200),
      truncated = json['truncated'] == true,
      clean = json['clean'] == true,
      canFinish = json['canFinish'] == true {
    if (!_hex(headOid, 40) ||
        !_hex(indexFingerprint, 64) ||
        !const {'clean', 'merge', 'other'}.contains(state) ||
        mergeHeads.any((id) => !_hex(id, 40)) ||
        (state == 'merge') != mergeHeads.isNotEmpty ||
        ['clean', 'truncated', 'canFinish'].any((key) => json[key] is! bool) ||
        (clean && (state != 'clean' || conflicts.isNotEmpty || truncated)) ||
        (canFinish &&
            (state != 'merge' || conflicts.isNotEmpty || truncated))) {
      throw const FormatException('Inconsistent Git integration snapshot');
    }
  }

  final String branch;
  final String headOid;
  final String state;
  final String indexFingerprint;
  final List<String> mergeHeads;
  final List<String> conflicts;
  final bool truncated;
  final bool clean;
  final bool canFinish;
  bool get merging => state == 'merge';

  Map<String, Object?> toJson() => {
    'branch': branch,
    'headOid': headOid,
    'state': state,
    'indexFingerprint': indexFingerprint,
    'mergeHeads': mergeHeads,
    'conflicts': conflicts,
    'truncated': truncated,
    'clean': clean,
    'canFinish': canFinish,
  };
}

class MobileGitConflictPreview {
  MobileGitConflictPreview.fromJson(Map<String, Object?> json)
    : path = _required(json, 'path'),
      workingDigest = _required(json, 'workingDigest'),
      base = json['base'] as String?,
      ours = json['ours'] as String?,
      theirs = json['theirs'] as String?,
      working = json['working'] as String? {
    if ((working == null && workingDigest != 'missing') ||
        (working != null && !_hex(workingDigest, 64)) ||
        [
          base,
          ours,
          theirs,
          working,
        ].any((text) => text != null && text.length > 128 * 1024)) {
      throw const FormatException('Invalid conflict preview');
    }
  }
  final String path;
  final String workingDigest;
  final String? base;
  final String? ours;
  final String? theirs;
  final String? working;
}

class MobileGitIntegrationState {
  MobileGitIntegrationState.fromJson(Map<String, Object?> json)
    : workspaceId = _required(json, 'workspaceId'),
      projectId = _required(json, 'projectId'),
      instanceId = _required(json, 'instanceId'),
      snapshot = MobileGitIntegrationSnapshot.fromJson(
        _object(json['snapshot']),
      ),
      action = json['action'] as String?,
      outcome = json['outcome'] as String?,
      preview = json['preview'] == null
          ? null
          : MobileGitConflictPreview.fromJson(_object(json['preview'])) {
    if ((action == null) != (outcome == null) ||
        (action != null &&
            !MobileGitIntegrationAction.values.any(
              (value) => value.name == action,
            )) ||
        (outcome != null &&
            !const {
              'completed',
              'aborted',
              'conflict',
              'unconfirmed',
            }.contains(outcome)) ||
        (preview != null &&
            (!snapshot.merging ||
                !snapshot.conflicts.contains(preview!.path)))) {
      throw const FormatException('Inconsistent integration receipt');
    }
  }
  final String workspaceId;
  final String projectId;
  final String instanceId;
  final MobileGitIntegrationSnapshot snapshot;
  final String? action;
  final String? outcome;
  final MobileGitConflictPreview? preview;

  bool sameWorkspace(MobileGitIntegrationState other) =>
      workspaceId == other.workspaceId &&
      projectId == other.projectId &&
      instanceId == other.instanceId &&
      snapshot.branch == other.snapshot.branch;

  Map<String, Object?> request(
    MobileGitIntegrationAction action,
    Map<String, Object?> extra,
  ) => {
    ...extra,
    'workspaceId': workspaceId,
    'expectedProjectId': projectId,
    'expectedInstanceId': instanceId,
    'expected': snapshot.toJson(),
    'action': action.name,
    'confirmed': true,
  };
}

class MobileGitIntegrationTarget {
  const MobileGitIntegrationTarget({
    required this.action,
    required this.oid,
    required this.label,
    this.branchName,
    this.remote = false,
    this.parents = const [],
  });
  final MobileGitIntegrationAction action;
  final String oid;
  final String label;
  final String? branchName;
  final bool remote;
  final List<String> parents;

  Map<String, Object?> payload({int? mainline}) {
    if (!_hex(oid, 40) ||
        !const {
          MobileGitIntegrationAction.merge,
          MobileGitIntegrationAction.rebase,
          MobileGitIntegrationAction.cherryPick,
        }.contains(action) ||
        (action != MobileGitIntegrationAction.cherryPick &&
            (branchName == null || branchName!.isEmpty)) ||
        (parents.length > 1 &&
            action == MobileGitIntegrationAction.cherryPick &&
            (mainline == null || mainline < 1 || mainline > parents.length))) {
      throw const FormatException('Invalid reviewed Git target');
    }
    return {
      'targetOid': oid,
      if (branchName != null) 'sourceName': branchName,
      if (branchName != null) 'sourceRemote': remote,
      'mainline': ?mainline,
    };
  }
}
