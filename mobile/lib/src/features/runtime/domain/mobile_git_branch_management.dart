import 'dart:convert';

import 'package:alera_mobile/src/core/json_payload_fields.dart';
import 'package:alera_mobile/src/features/runtime/domain/workspace_summary.dart';

const mobileWorkspaceGitBranchManageCapability =
    'mobileWorkspaceGitBranchManageV1';
const mobileBranchCatalogLimit = 512;

enum MobileLocalBranchAction { create, rename, delete, track }

const mobileWorkspaceGitBranchRemoteCapability =
    'mobileWorkspaceGitBranchRemoteV1';

const mobileWorkspaceGitRemoteCheckoutCapability =
    'mobileWorkspaceGitRemoteCheckoutV1';

const mobileWorkspaceGitBranchWorktreeCapability =
    'mobileWorkspaceGitBranchWorktreeV1';

const mobileWorkspaceGitRemoteWorktreeCapability =
    'mobileWorkspaceGitRemoteWorktreeV1';

class MobileGitRemoteCheckoutReview {
  MobileGitRemoteCheckoutReview._(this.plan);
  final Map<String, Object?> plan;
  String get sourceBranch => plan['sourceBranch'] as String;
  String get sourceOid => plan['sourceOid'] as String;
  String get localBranch => plan['localBranch'] as String;
  String get previousBranch => plan['expectedBranch'] as String;

  static bool permits(
    MobileLocalBranchCatalog catalog,
    MobileLocalBranch source,
  ) =>
      catalog.canMutate &&
      !catalog.remoteTruncated &&
      source.remote &&
      validMobileLocalBranchName(source.name) &&
      source.name.contains('/') &&
      _oid(source.oid) &&
      catalog.find(source.name, remote: true)?.matches(source) == true;

  static Map<String, Object?> request(
    MobileLocalBranchCatalog catalog,
    MobileLocalBranch source,
  ) {
    if (!permits(catalog, source)) {
      throw ArgumentError('Select a reviewed remote branch.');
    }
    return {
      'workspaceId': catalog.workspaceId,
      'expectedProjectId': catalog.projectId,
      'expectedInstanceId': catalog.instanceId,
      'expectedBranch': catalog.branch,
      'expectedHeadOid': catalog.headOid,
      'sourceBranch': source.name,
      'sourceOid': source.oid,
    };
  }

  factory MobileGitRemoteCheckoutReview.fromJson(
    Map<String, Object?> json,
    MobileLocalBranchCatalog catalog,
    MobileLocalBranch source,
  ) {
    final expected = request(catalog, source);
    final remote = json['remote'];
    final local = json['localBranch'];
    if (json.length != expected.length + 2 ||
        !expected.entries.every((entry) => json[entry.key] == entry.value) ||
        remote is! String ||
        local is! String ||
        !validMobileLocalBranchName(remote) ||
        !validMobileLocalBranchName(local) ||
        '$remote/$local' != source.name ||
        catalog.find(local) != null) {
      throw const FormatException('Invalid remote checkout review.');
    }
    return MobileGitRemoteCheckoutReview._(Map.unmodifiable(json));
  }

  WorkspaceSummary verifyReceipt(Map<String, Object?> json) {
    final returned = asJsonMap(json['plan']);
    final raw = asJsonMap(json['workspace']);
    final workspace = WorkspaceSummary.fromJson(raw);
    if (returned.length != plan.length ||
        !plan.entries.every((entry) => returned[entry.key] == entry.value) ||
        json['headOid'] != sourceOid ||
        json['upstream'] != sourceBranch ||
        workspace.id != plan['workspaceId'] ||
        workspace.projectId != plan['expectedProjectId'] ||
        raw['instanceId'] != plan['expectedInstanceId'] ||
        workspace.branch != localBranch ||
        workspace.path.isEmpty ||
        workspace.status != 'active' ||
        workspace.isArchived ||
        workspace.sourceBranch != null) {
      throw StateError('Host did not confirm the reviewed checkout.');
    }
    return workspace;
  }
}

enum MobileGitBranchRemoteAction { pull, push, deleteRemote }

class MobileGitBranchRemoteReview {
  MobileGitBranchRemoteReview._(this.plan);
  final Map<String, Object?> plan;

  String get remote => plan['remote'] as String;
  String get remoteBranch => plan['remoteBranch'] as String;
  String get sourceBranch => plan['sourceBranch'] as String;
  String get sourceOid => plan['sourceOid'] as String;
  bool get publish => plan['publish'] == true;
  String? get targetWorkspaceName => plan['targetWorkspaceName'] as String?;

  /// Classic's remote-row Pull action is exclusively the current branch's
  /// configured upstream. A different remote row must never redirect it.
  void verifyCurrentUpstreamPull(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch selectedUpstream,
  ) {
    final current = observed.currentUpstreamPullSource(selectedUpstream);
    if (current == null) {
      throw StateError('Selected remote is not the current upstream.');
    }
    MobileGitBranchRemoteReview.fromJson(
      plan,
      observed,
      current,
      MobileGitBranchRemoteAction.pull,
    );
    if (plan['targetWorkspaceId'] != observed.workspaceId ||
        plan['targetInstanceId'] != observed.instanceId ||
        '$remote/$remoteBranch' != selectedUpstream.name ||
        publish) {
      throw StateError('Host did not review the current worktree.');
    }
  }

  static Map<String, Object?> request(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
    MobileGitBranchRemoteAction action,
  ) {
    if (!observed.remoteActions ||
        observed.operationInProgress ||
        observed.find(source.name, remote: source.remote)?.matches(source) !=
            true ||
        source.remote != (action == MobileGitBranchRemoteAction.deleteRemote)) {
      throw ArgumentError('Select a reviewed branch and remote action.');
    }
    return {
      'workspaceId': observed.workspaceId,
      'expectedProjectId': observed.projectId,
      'expectedInstanceId': observed.instanceId,
      'expectedBranch': observed.branch,
      'expectedHeadOid': observed.headOid,
      'sourceBranch': source.name,
      'sourceOid': source.oid,
      'sourceRemote': source.remote,
      'action': action.name,
    };
  }

  factory MobileGitBranchRemoteReview.fromJson(
    Map<String, Object?> json,
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
    MobileGitBranchRemoteAction action,
  ) {
    final expected = request(observed, source, action);
    final remote = json['remote'];
    final remoteBranch = json['remoteBranch'];
    final targetId = json['targetWorkspaceId'];
    final targetName = json['targetWorkspaceName'];
    final targetInstance = json['targetInstanceId'];
    if (json['projectId'] != observed.projectId ||
        json['instanceId'] != observed.instanceId ||
        !expected.entries
            .where(
              (entry) =>
                  entry.key != 'expectedProjectId' &&
                  entry.key != 'expectedInstanceId',
            )
            .every((entry) => json[entry.key] == entry.value) ||
        remote is! String ||
        remoteBranch is! String ||
        !validMobileLocalBranchName(remote) ||
        !validMobileLocalBranchName(remoteBranch) ||
        json['publish'] is! bool ||
        (json['publish'] == true &&
            (action != MobileGitBranchRemoteAction.push ||
                source.upstream != null ||
                remoteBranch != source.name)) ||
        (source.remote && '$remote/$remoteBranch' != source.name) ||
        (!source.remote &&
            source.upstream != null &&
            '$remote/$remoteBranch' != source.upstream) ||
        (targetId == null) != (targetName == null) ||
        (targetId == null) != (targetInstance == null) ||
        (targetId != null &&
            (action != MobileGitBranchRemoteAction.pull ||
                targetId is! String ||
                targetId.isEmpty ||
                targetName is! String ||
                targetInstance is! String ||
                targetInstance.isEmpty)) ||
        (action == MobileGitBranchRemoteAction.pull &&
            targetId != source.workspaceId)) {
      throw const FormatException('Invalid selected branch remote review.');
    }
    return MobileGitBranchRemoteReview._(Map.unmodifiable(json));
  }

  String? verifyReceipt(Map<String, Object?> json) {
    final resultPlan = asJsonMap(json['plan']);
    final result = json['resultOid'];
    if (resultPlan.length != plan.length ||
        !plan.entries.every((e) => resultPlan[e.key] == e.value) ||
        (plan['action'] == 'deleteRemote'
            ? result != null
            : result is! String ||
                  !_oid(result) ||
                  (plan['action'] == 'push' && result != sourceOid))) {
      throw StateError('Host did not confirm selected branch operation.');
    }
    return result as String?;
  }
}

bool validMobileLocalBranchName(String name) =>
    name.isNotEmpty &&
    utf8.encode(name).length <= 240 &&
    name.trim() == name &&
    name != 'HEAD' &&
    name != '@' &&
    !name.startsWith('-') &&
    !name.startsWith('refs/') &&
    !name.endsWith('.') &&
    !name.contains('..') &&
    !name.contains('@{') &&
    !RegExp(r'[\x00-\x20\x7f~^:?*\[\\]').hasMatch(name) &&
    name
        .split('/')
        .every(
          (part) =>
              part.isNotEmpty &&
              !part.startsWith('.') &&
              !part.endsWith('.lock'),
        );

bool _oid(String value) => RegExp(r'^[0-9a-f]{40}$').hasMatch(value);

class MobileLocalBranch {
  const MobileLocalBranch({
    required this.name,
    required this.oid,
    required this.protected,
    required this.merged,
    this.remote = false,
    this.upstream,
    this.workspaceId,
    this.workspaceName,
  });

  final String name;
  final String oid;
  final bool protected;
  final bool merged;
  final bool remote;
  final String? upstream;
  final String? workspaceId;
  final String? workspaceName;

  factory MobileLocalBranch.fromJson(Map<String, Object?> json) {
    final name = json.requiredString('name');
    final oid = json.requiredString('oid');
    if (name.isEmpty ||
        !_oid(oid) ||
        json['protected'] is! bool ||
        json['merged'] is! bool ||
        (json.containsKey('remote') && json['remote'] is! bool) ||
        (json['upstream'] != null && json['upstream'] is! String) ||
        (json['workspaceId'] == null) != (json['workspaceName'] == null) ||
        (json['workspaceId'] != null &&
            (json['workspaceId'] is! String ||
                (json['workspaceId'] as String).isEmpty ||
                json['workspaceName'] is! String ||
                json['remote'] == true ||
                json['protected'] != true))) {
      throw const FormatException('Invalid local branch');
    }
    return MobileLocalBranch(
      name: name,
      oid: oid,
      protected: json['protected'] as bool,
      merged: json['merged'] as bool,
      remote: json['remote'] == true,
      upstream: json['upstream'] as String?,
      workspaceId: json['workspaceId'] as String?,
      workspaceName: json['workspaceName'] as String?,
    );
  }

  bool matches(MobileLocalBranch other) =>
      name == other.name &&
      oid == other.oid &&
      protected == other.protected &&
      merged == other.merged &&
      remote == other.remote &&
      upstream == other.upstream &&
      workspaceId == other.workspaceId &&
      workspaceName == other.workspaceName;
}

class MobileLocalBranchCatalog {
  MobileLocalBranchCatalog({
    required this.workspaceId,
    required this.projectId,
    required this.instanceId,
    required this.branch,
    required this.headOid,
    required this.operationInProgress,
    required this.truncated,
    required List<MobileLocalBranch> items,
    List<MobileLocalBranch>? remoteItems,
    this.remoteTruncated = false,
    this.remoteActions = false,
  }) : items = List.unmodifiable(items),
       remoteItems = remoteItems == null
           ? null
           : List.unmodifiable(remoteItems);

  final String workspaceId;
  final String projectId;
  final String instanceId;
  final String branch;
  final String headOid;
  final bool operationInProgress;
  final bool truncated;
  final List<MobileLocalBranch> items;
  // Null means the paired Host predates remote branch management.
  final List<MobileLocalBranch>? remoteItems;
  final bool remoteTruncated;
  final bool remoteActions;

  factory MobileLocalBranchCatalog.fromJson(Map<String, Object?> json) {
    final workspace = json.requiredString('workspaceId');
    final project = json.requiredString('projectId');
    final instance = json.requiredString('instanceId');
    final branch = json.requiredString('branch');
    final head = json.requiredString('headOid');
    final raw = json['items'];
    final rawRemote = json['remoteItems'];
    if ((rawRemote == null && json.containsKey('remoteTruncated')) ||
        (rawRemote != null &&
            (rawRemote is! List ||
                rawRemote.length > mobileBranchCatalogLimit ||
                json['remoteTruncated'] is! bool))) {
      throw const FormatException('Invalid remote branch catalog');
    }
    if (workspace.isEmpty ||
        project.isEmpty ||
        instance.isEmpty ||
        branch.isEmpty ||
        !_oid(head) ||
        raw is! List ||
        raw.length > mobileBranchCatalogLimit ||
        json['operationInProgress'] is! bool ||
        json['truncated'] is! bool) {
      throw const FormatException('Invalid local branch catalog');
    }
    final items = raw
        .map((item) => MobileLocalBranch.fromJson(asJsonMap(item)))
        .toList();
    final truncated = json['truncated'] as bool;
    final remoteItems = rawRemote == null
        ? null
        : (rawRemote as List)
              .map((item) => MobileLocalBranch.fromJson(asJsonMap(item)))
              .toList();
    if (remoteItems != null &&
        (remoteItems.any(
              (item) =>
                  !item.remote ||
                  !item.protected ||
                  !item.name.contains('/') ||
                  !validMobileLocalBranchName(item.name),
            ) ||
            remoteItems.map((item) => item.name).toSet().length !=
                remoteItems.length)) {
      throw const FormatException('Inconsistent remote branch catalog');
    }
    if (items.any((item) => item.remote) ||
        items.map((item) => item.name).toSet().length != items.length ||
        (!truncated &&
            items
                    .where(
                      (item) =>
                          item.name == branch &&
                          item.oid == head &&
                          item.protected,
                    )
                    .length !=
                1)) {
      throw const FormatException('Inconsistent local branch catalog');
    }
    return MobileLocalBranchCatalog(
      workspaceId: workspace,
      projectId: project,
      instanceId: instance,
      branch: branch,
      headOid: head,
      operationInProgress: json['operationInProgress'] as bool,
      truncated: truncated,
      items: items,
      remoteItems: remoteItems,
      remoteTruncated: json['remoteTruncated'] == true,
      remoteActions: json['remoteActions'] == true,
    );
  }

  bool get canMutate => !truncated && !operationInProgress && items.isNotEmpty;

  bool canOpenNewWorktree(MobileLocalBranch source) =>
      canMutate &&
      !source.remote &&
      !source.protected &&
      source.workspaceId == null &&
      source.name != branch &&
      validMobileLocalBranchName(source.name) &&
      _oid(source.oid) &&
      find(source.name)?.matches(source) == true;

  Map<String, Object?> reviewNewWorktree(MobileLocalBranch source) {
    if (!canOpenNewWorktree(source)) {
      throw ArgumentError('Review an available local branch first.');
    }
    return {
      'workspaceId': workspaceId,
      'instanceId': instanceId,
      'currentBranch': branch,
      'headOid': headOid,
      'targetOid': source.oid,
    };
  }

  bool matchesNewWorktree(
    MobileLocalBranch source,
    WorkspaceSummary workspace,
  ) =>
      workspace.id.isNotEmpty &&
      workspace.id != workspaceId &&
      workspace.projectId == projectId &&
      workspace.branch == source.name &&
      workspace.kind == 'linked' &&
      workspace.status == 'active' &&
      !workspace.isArchived &&
      workspace.reusesExistingBranch &&
      workspace.sourceBranch == null;

  bool canOpenRemoteWorktree(MobileLocalBranch source) =>
      canMutate &&
      !remoteTruncated &&
      source.remote &&
      source.name.contains('/') &&
      validMobileLocalBranchName(source.name) &&
      _oid(source.oid) &&
      items.length < mobileBranchCatalogLimit &&
      find(source.name, remote: true)?.matches(source) == true;

  bool permitsRemoteWorktree(MobileLocalBranch source, String name) =>
      canOpenRemoteWorktree(source) &&
      permits(MobileLocalBranchAction.track, source, newBranch: name);

  Map<String, Object?> reviewRemoteWorktree(
    MobileLocalBranch source,
    String name,
  ) {
    if (!permitsRemoteWorktree(source, name)) {
      throw ArgumentError('Review a remote branch and unused local name.');
    }
    return {
      'workspaceId': workspaceId,
      'instanceId': instanceId,
      'currentBranch': branch,
      'headOid': headOid,
      'targetOid': source.oid,
      'remoteSource': source.name,
    };
  }

  bool matchesRemoteWorktree(
    MobileLocalBranch source,
    String name,
    WorkspaceSummary workspace,
  ) =>
      workspace.id.isNotEmpty &&
      workspace.id != workspaceId &&
      workspace.projectId == projectId &&
      workspace.branch == name &&
      workspace.kind == 'linked' &&
      workspace.status == 'active' &&
      !workspace.isArchived &&
      !workspace.reusesExistingBranch &&
      workspace.sourceBranch == source.name;

  MobileLocalBranch? currentUpstreamPullSource(MobileLocalBranch remote) {
    if (!remoteActions ||
        !canMutate ||
        remoteTruncated ||
        !remote.remote ||
        !validMobileLocalBranchName(remote.name) ||
        find(remote.name, remote: true)?.matches(remote) != true) {
      return null;
    }
    final current = find(branch);
    if (current == null ||
        !current.protected ||
        current.oid != headOid ||
        current.workspaceId != workspaceId ||
        current.upstream != remote.name) {
      return null;
    }
    return current;
  }

  MobileLocalBranch? find(String name, {bool remote = false}) =>
      (remote ? remoteItems ?? const <MobileLocalBranch>[] : items)
          .where((item) => item.name == name)
          .singleOrNull;

  bool permits(
    MobileLocalBranchAction action,
    MobileLocalBranch source, {
    String? newBranch,
  }) {
    if (!canMutate ||
        find(source.name, remote: source.remote)?.matches(source) != true ||
        !validMobileLocalBranchName(source.name) ||
        !_oid(source.oid)) {
      return false;
    }
    if (source.remote || action == MobileLocalBranchAction.track) {
      return source.remote &&
          action == MobileLocalBranchAction.track &&
          !remoteTruncated &&
          newBranch != null &&
          validMobileLocalBranchName(newBranch) &&
          find(newBranch) == null &&
          items.length < mobileBranchCatalogLimit;
    }
    if (action != MobileLocalBranchAction.create &&
        (source.protected ||
            source.name == branch ||
            source.name == 'main' ||
            source.name == 'master')) {
      return false;
    }
    if (action == MobileLocalBranchAction.delete) {
      return source.merged && newBranch == null;
    }
    return newBranch != null &&
        validMobileLocalBranchName(newBranch) &&
        find(newBranch) == null &&
        (action != MobileLocalBranchAction.create ||
            items.length < mobileBranchCatalogLimit);
  }

  bool sameHead(MobileLocalBranchCatalog other) =>
      workspaceId == other.workspaceId &&
      projectId == other.projectId &&
      instanceId == other.instanceId &&
      branch == other.branch &&
      headOid == other.headOid;

  Map<String, Object?> requestFor(
    MobileLocalBranchAction action,
    MobileLocalBranch source, {
    String? newBranch,
  }) {
    if (!permits(action, source, newBranch: newBranch)) {
      throw ArgumentError(
        'Review an eligible local branch and exact destination.',
      );
    }
    return {
      'workspaceId': workspaceId,
      'expectedProjectId': projectId,
      'expectedInstanceId': instanceId,
      'expectedBranch': branch,
      'expectedHeadOid': headOid,
      'sourceBranch': source.name,
      'sourceOid': source.oid,
      'action': action.name,
      'newBranch': newBranch,
      'confirmed': true,
    };
  }

  MobileLocalBranchCatalog verifyReceipt(
    Map<String, Object?> json,
    MobileLocalBranchAction action,
    MobileLocalBranch source, {
    String? newBranch,
  }) {
    final result = MobileLocalBranchCatalog.fromJson(json);
    final preservedSource =
        result.find(source.name, remote: source.remote)?.oid == source.oid;
    final destination = newBranch == null ? null : result.find(newBranch);
    if (!sameHead(result) ||
        result.truncated ||
        result.operationInProgress ||
        json['action'] != action.name ||
        json['sourceBranch'] != source.name ||
        json['sourceOid'] != source.oid ||
        json['newBranch'] != newBranch ||
        (action == MobileLocalBranchAction.track &&
            (result.remoteTruncated || destination?.upstream != source.name)) ||
        (action == MobileLocalBranchAction.create ||
                action == MobileLocalBranchAction.track
            ? !preservedSource
            : result.find(source.name) != null) ||
        (action != MobileLocalBranchAction.delete &&
            destination?.oid != source.oid)) {
      throw StateError('Host did not confirm the reviewed branch operation.');
    }
    return result;
  }
}
