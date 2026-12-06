import 'dart:convert';

import 'package:alera_mobile/src/core/json_payload_fields.dart';

const mobileWorkspaceGitBranchManageCapability =
    'mobileWorkspaceGitBranchManageV1';
const mobileBranchCatalogLimit = 512;

enum MobileLocalBranchAction { create, rename, delete, track }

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
    );
  }

  bool get canMutate => !truncated && !operationInProgress && items.isNotEmpty;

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
