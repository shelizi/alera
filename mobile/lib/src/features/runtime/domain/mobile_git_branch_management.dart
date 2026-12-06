import 'dart:convert';

import 'package:alera_mobile/src/core/json_payload_fields.dart';

const mobileWorkspaceGitBranchManageCapability =
    'mobileWorkspaceGitBranchManageV1';
const mobileBranchCatalogLimit = 512;

enum MobileLocalBranchAction { create, rename, delete }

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
  });

  final String name;
  final String oid;
  final bool protected;
  final bool merged;

  factory MobileLocalBranch.fromJson(Map<String, Object?> json) {
    final name = json.requiredString('name');
    final oid = json.requiredString('oid');
    if (name.isEmpty ||
        !_oid(oid) ||
        json['protected'] is! bool ||
        json['merged'] is! bool) {
      throw const FormatException('Invalid local branch');
    }
    return MobileLocalBranch(
      name: name,
      oid: oid,
      protected: json['protected'] as bool,
      merged: json['merged'] as bool,
    );
  }

  bool matches(MobileLocalBranch other) =>
      name == other.name &&
      oid == other.oid &&
      protected == other.protected &&
      merged == other.merged;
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
  }) : items = List.unmodifiable(items);

  final String workspaceId;
  final String projectId;
  final String instanceId;
  final String branch;
  final String headOid;
  final bool operationInProgress;
  final bool truncated;
  final List<MobileLocalBranch> items;

  factory MobileLocalBranchCatalog.fromJson(Map<String, Object?> json) {
    final workspace = json.requiredString('workspaceId');
    final project = json.requiredString('projectId');
    final instance = json.requiredString('instanceId');
    final branch = json.requiredString('branch');
    final head = json.requiredString('headOid');
    final raw = json['items'];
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
    if (items.map((item) => item.name).toSet().length != items.length ||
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
    );
  }

  bool get canMutate => !truncated && !operationInProgress && items.isNotEmpty;

  MobileLocalBranch? find(String name) =>
      items.where((item) => item.name == name).singleOrNull;

  bool permits(
    MobileLocalBranchAction action,
    MobileLocalBranch source, {
    String? newBranch,
  }) {
    if (!canMutate ||
        find(source.name)?.matches(source) != true ||
        !validMobileLocalBranchName(source.name) ||
        !_oid(source.oid)) {
      return false;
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
    final preservedSource = result.find(source.name)?.oid == source.oid;
    final destination = newBranch == null ? null : result.find(newBranch);
    if (!sameHead(result) ||
        result.truncated ||
        result.operationInProgress ||
        json['action'] != action.name ||
        json['sourceBranch'] != source.name ||
        json['sourceOid'] != source.oid ||
        json['newBranch'] != newBranch ||
        (action == MobileLocalBranchAction.create
            ? !preservedSource
            : result.find(source.name) != null) ||
        (action != MobileLocalBranchAction.delete &&
            destination?.oid != source.oid)) {
      throw StateError('Host did not confirm the reviewed branch operation.');
    }
    return result;
  }
}
