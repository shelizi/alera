import 'package:alera/src/features/workbench/domain/workspace_section.dart';
import 'package:alera/src/features/workbench/application/workspace_section_repository.dart';

import 'dart:async';

import 'package:alera/src/features/workbench/application/workbench_repository.dart';
import 'package:alera/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:alera/src/features/workbench/infra/terminal_host/terminal_host_client_models.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_change_coalescer.dart';
import 'package:alera/src/shared/infra/runtime/runtime_snapshot_stream.dart';

part 'runtime_workbench_sections.dart';

class RuntimeWorkbenchRepository(
  @override final RuntimeHostClient _client, {
  final Future<void> Function()? beforeAccess,
  RuntimeChangeCoalescer? coalescer,
}) with _RuntimeWorkbenchSections
    implements
        WorkbenchRepository,
        WorkbenchScopedTabRemovalRepository,
        WorkbenchObservedTabRemovalRepository,
        WorkbenchViewBoundTabRemovalRepository,
        WorkbenchTabPinRepository,
        WorkbenchSharedScratchRepository {
  this : _coalescer = coalescer ?? RuntimeChangeCoalescer();

  @override
  final RuntimeChangeCoalescer _coalescer;

  @override
  Future<List<Workspace>> listWorkspaces(String projectId) async {
    await _ensureReady();
    final payload = await _client.runtimeRequest(
      'workspace.list',
      <String, Object?>{'projectId': projectId},
      runtimeSnapshotRequestTimeout,
    );
    return _asList(payload).map(_workspaceFromJson).toList(growable: false);
  }

  @override
  Stream<List<Workspace>> watchWorkspaces(String projectId) {
    return runtimeSnapshotStream(
      client: _client,
      eventNames: const <String>{
        'workspacesChanged',
        'workspaceTagsChanged',
        'workspaceRelationsChanged',
      },
      readSnapshot: () => listWorkspaces(projectId),
      coalesceKey: 'workspaces:$projectId',
      coalescer: _coalescer,
      matchesScope: runtimeScopeMatcher('projectId', projectId),
    );
  }

  @override
  Future<Workspace?> findWorkspaceById(String workspaceId) async {
    await _ensureReady();
    final payload = await _client.runtimeRequest(
      'workspace.find',
      <String, Object?>{'id': workspaceId},
    );
    if (payload == null) {
      return null;
    }
    return _workspaceFromJson(_asMap(payload));
  }

  @override
  Future<Workspace> upsertWorkspace(Workspace workspace) async {
    await _ensureReady();
    final payload = await _client.runtimeRequest(
      'workspace.upsert',
      _workspaceToJson(workspace),
    );
    return _workspaceFromJson(_asMap(payload));
  }

  @override
  Future<Workspace> setWorkspacePinned(
    String workspaceId,
    bool isPinned,
  ) async {
    await _ensureReady();
    final payload = await _client.runtimeRequest(
      'workspace.setPinned',
      <String, Object?>{'id': workspaceId, 'isPinned': isPinned},
    );
    return _workspaceFromJson(_asMap(payload));
  }

  @override
  Future<void> removeWorkspace(
    String workspaceId, {
    bool cascadeTabs = true,
  }) async {
    await _ensureReady();
    await _client.runtimeRequest('workspace.remove', <String, Object?>{
      'id': workspaceId,
      'cascadeTabs': cascadeTabs,
    });
  }

  @override
  Future<void> removeWorkspacesForProject(String projectId) async {
    await _ensureReady();
    await _client.runtimeRequest(
      'workspace.removeForProject',
      <String, Object?>{'projectId': projectId},
    );
  }

  @override
  Future<List<WorkspaceTabRecord>> listWorkspaceTabs(String workspaceId) async {
    await _ensureReady();
    final payload = await _client.runtimeRequest('tab.list', <String, Object?>{
      'workspaceId': workspaceId,
    }, runtimeSnapshotRequestTimeout);
    return _asList(payload)
        .map(_tabFromJson)
        .whereType<WorkspaceTabRecord>()
        .toList(growable: false);
  }

  @override
  Stream<List<WorkspaceTabRecord>> watchWorkspaceTabs(String workspaceId) {
    return runtimeSnapshotStream(
      client: _client,
      eventNames: const <String>{'workspaceTabsChanged'},
      readSnapshot: () => listWorkspaceTabs(workspaceId),
      coalesceKey: 'tabs:$workspaceId',
      coalescer: _coalescer,
      matchesScope: runtimeScopeMatcher('workspaceId', workspaceId),
    );
  }

  @override
  Future<WorkspaceTabRecord?> findWorkspaceTabById(String tabId) async {
    await _ensureReady();
    final payload = await _client.runtimeRequest('tab.find', <String, Object?>{
      'id': tabId,
    });
    if (payload == null) {
      return null;
    }
    return _tabFromJson(_asMap(payload));
  }

  bool? _sharedScratchSupported;

  @override
  Future<bool> supportsSharedScratch() async {
    final cached = _sharedScratchSupported;
    if (cached != null) return cached;
    await _ensureReady();
    final status = _asMap(await _client.runtimeRequest('status.get'));
    final capabilities = status['runtimeCapabilities'];
    final supported = capabilities is List &&
        capabilities.contains('sharedScratchTabsV1');
    _sharedScratchSupported = supported;
    return supported;
  }

  @override
  Future<WorkspaceScratchDocument?> readWorkspaceScratch({
    required String workspaceId,
    required String tabId,
  }) async {
    await _ensureReady();
    final payload = await _client.runtimeRequest('tab.scratch.read', {
      'workspaceId': workspaceId,
      'tabId': tabId,
    }, runtimeSnapshotRequestTimeout);
    if (payload == null) return null;
    return _workspaceScratchFromJson(_asMap(payload));
  }

  @override
  Future<WorkspaceScratchDocument> compareAndSetWorkspaceScratch({
    required String workspaceId,
    required String tabId,
    required int expectedRevision,
    required String content,
  }) async {
    await _ensureReady();
    final payload = await _client.runtimeRequest('tab.scratch.write', {
      'workspaceId': workspaceId,
      'tabId': tabId,
      'expectedRevision': expectedRevision,
      'content': content,
    }, runtimeSnapshotRequestTimeout);
    return _workspaceScratchFromJson(_asMap(payload));
  }

  @override
  Stream<WorkspaceScratchDocument?> watchWorkspaceScratch({
    required String workspaceId,
    required String tabId,
  }) {
    return runtimeSnapshotStream<WorkspaceScratchDocument?>(
      client: _client,
      eventNames: const <String>{'workspaceTabsChanged'},
      readSnapshot: () => readWorkspaceScratch(
        workspaceId: workspaceId,
        tabId: tabId,
      ),
      coalesceKey: 'scratch:$workspaceId:$tabId',
      coalescer: _coalescer,
      matchesScope: runtimeScopeMatcher('workspaceId', workspaceId),
    );
  }

  @override
  Future<WorkspaceTabRecord> upsertWorkspaceTab(
    WorkspaceTabRecord tab, {
    bool manualRename = false,
  }) async {
    await _ensureReady();
    final payload = await _client.runtimeRequest(
      manualRename ? 'tab.rename' : 'tab.upsert',
      manualRename
          ? <String, Object?>{'id': tab.id, 'title': tab.title}
          : _tabToJson(tab),
    );
    return _tabFromJson(_asMap(payload)) ??
        (throw StateError('Workspace tab upsert returned a retired tab kind.'));
  }

  @override
  Future<WorkspaceTabRecord> compareAndSetWorkspaceTabPinned(
    WorkspaceTabRecord observed,
    bool pinned,
  ) async {
    await _ensureReady();
    final payload = await _client.runtimeRequest('tab.pin.cas', {
      'workspaceId': observed.workspaceId,
      'id': observed.id,
      'expectedUpdatedAt': observed.updatedAt.toUtc().toIso8601String(),
      'expectedPinned': observed.isPinned,
      'pinned': pinned,
      'expectedTerminalSessionId':
          observed.payload[workspaceTabTerminalSessionIdPayloadKey],
    });
    return _tabFromJson(_asMap(payload)) ??
        (throw StateError('Host pin CAS returned an invalid tab'));
  }

  @override
  Future<void> removeWorkspaceTab(String tabId) async {
    await _removeWorkspaceTabWithRetry(tabId);
  }

  @override
  Future<void> removeWorkspaceTabForWorkspace(
    String tabId,
    String expectedWorkspaceId,
  ) async {
    await _removeWorkspaceTabWithRetry(
      tabId,
      expectedWorkspaceId: expectedWorkspaceId,
    );
  }

  @override
  Future<void> removeObservedWorkspaceTabForWorkspace(
    WorkspaceTabRecord observedTab,
    String expectedWorkspaceId,
  ) async {
    if (observedTab.workspaceId != expectedWorkspaceId) {
      throw StateError('Tab close snapshot has the wrong workspace.');
    }
    final receipt = observedTab.payload['lastTerminalTabTransfer'];
    final String? observedMutationId;
    if (receipt is Map) {
      final receiptId = receipt['id'];
      if (receiptId is! String || receiptId.isEmpty) {
        throw StateError(
          'Moved Terminal is missing its observed transfer receipt.',
        );
      }
      observedMutationId = receiptId;
    } else {
      observedMutationId = null;
    }
    // Never replace the view's observed ID with a fresh Host lookup.
    // A -> B -> A can restore the workspace without restoring this receipt.
    await _removeWorkspaceTabWithRetry(
      observedTab.id,
      expectedWorkspaceId: expectedWorkspaceId,
      expectedTransferMutationId: observedMutationId,
    );
  }

  @override
  Future<void> removeObservedWorkspaceTabWithViewLease(
    WorkspaceTabRecord observedTab,
    String expectedWorkspaceId,
    String expectedViewLeaseId,
  ) async {
    if (observedTab.workspaceId != expectedWorkspaceId ||
        observedTab.kind != WorkspaceTabKind.terminal ||
        expectedViewLeaseId.trim().isEmpty) {
      throw StateError('Moved Terminal close has invalid observed view scope.');
    }
    final receipt = observedTab.payload['lastTerminalTabTransfer'];
    final receiptId = receipt is Map ? receipt['id'] : null;
    if (receiptId is! String || receiptId.trim().isEmpty) {
      throw StateError(
        'Moved Terminal close has no observed transfer receipt.',
      );
    }
    // No Host lookup: use the click-time owner/receipt/view capability even
    // when the first attempt times out or the Runtime socket reconnects.
    await _removeWorkspaceTabWithRetry(
      observedTab.id,
      expectedWorkspaceId: expectedWorkspaceId,
      expectedTransferMutationId: receiptId,
      expectedViewLeaseId: expectedViewLeaseId,
    );
  }

  Future<void> _removeWorkspaceTabWithRetry(
    String tabId, {
    String? expectedWorkspaceId,
    String? expectedTransferMutationId,
    String? expectedViewLeaseId,
  }) async {
    await _ensureReady();
    try {
      await _removeWorkspaceTab(
        tabId,
        expectedWorkspaceId: expectedWorkspaceId,
        expectedTransferMutationId: expectedTransferMutationId,
        expectedViewLeaseId: expectedViewLeaseId,
      );
    } on TerminalHostRequestTimeoutException catch (error) {
      if (error.requestType != 'tab.remove') {
        rethrow;
      }
      // The host may commit after the client stops waiting. Replaying this
      // idempotent removal obtains an authoritative response instead of
      // treating an ambiguous timeout as success.
      await _removeWorkspaceTab(
        tabId,
        expectedWorkspaceId: expectedWorkspaceId,
        expectedTransferMutationId: expectedTransferMutationId,
        expectedViewLeaseId: expectedViewLeaseId,
      );
    } on TerminalHostConnectionClosedException {
      // The request may have reached the host before the disconnect. The
      // sidecar's remove contract is idempotent, so one replay is safe.
      await _removeWorkspaceTab(
        tabId,
        expectedWorkspaceId: expectedWorkspaceId,
        expectedTransferMutationId: expectedTransferMutationId,
        expectedViewLeaseId: expectedViewLeaseId,
      );
    }
  }

  Future<void> _removeWorkspaceTab(
    String tabId, {
    String? expectedWorkspaceId,
    String? expectedTransferMutationId,
    String? expectedViewLeaseId,
  }) async {
    await _client.runtimeRequest('tab.remove', <String, Object?>{
      'id': tabId,
      if (expectedWorkspaceId != null)
        'expectedWorkspaceId': expectedWorkspaceId,
      if (expectedTransferMutationId != null)
        'expectedTransferMutationId': expectedTransferMutationId,
      if (expectedViewLeaseId != null)
        'expectedViewLeaseId': expectedViewLeaseId,
    });
  }

  @override
  Future<void> removeWorkspaceTabsForWorkspace(String workspaceId) async {
    await _ensureReady();
    await _client.runtimeRequest('tab.removeForWorkspace', <String, Object?>{
      'workspaceId': workspaceId,
    });
  }

  @override
  Future<WorkbenchLayout?> findWorkbenchLayout(String workspaceId) async {
    await _ensureReady();
    final payload = await _client.runtimeRequest(
      'layout.find',
      <String, Object?>{'workspaceId': workspaceId},
    );
    if (payload == null) {
      return null;
    }
    final map = _asMap(payload);
    return WorkbenchLayout.fromJson(_asMap(map['data']));
  }

  @override
  Future<WorkbenchLayout> upsertWorkbenchLayout(WorkbenchLayout layout) async {
    await _ensureReady();
    final payload = await _client.runtimeRequest(
      'layout.upsert',
      <String, Object?>{
        'workspaceId': layout.workspaceId,
        'data': layout.toMap(),
      },
    );
    final map = _asMap(payload);
    return WorkbenchLayout.fromJson(_asMap(map['data']));
  }

  @override
  Future<void> removeWorkbenchLayout(String workspaceId) async {
    await _ensureReady();
    await _client.runtimeRequest('layout.remove', <String, Object?>{
      'workspaceId': workspaceId,
    });
  }

  @override
  Future<void> _ensureReady() async {
    final callback = beforeAccess;
    if (callback != null) {
      await callback();
    }
  }
}

Workspace _workspaceFromJson(Map<String, Object?> json) {
  return Workspace(
    id: json['id'] as String,
    instanceId: json['instanceId'] as String?,
    hostId: (json['hostId'] as String?) ?? 'local',
    projectId: json['projectId'] as String,
    name: json['name'] as String,
    branch: _emptyToNull(json['branch']),
    path: json['path'] as String,
    createdAt: DateTime.parse(json['createdAt'] as String).toUtc(),
    updatedAt: DateTime.parse(json['updatedAt'] as String).toUtc(),
    kind: WorkspaceKind.values.firstWhere(
      (kind) => kind.name == json['kind'],
      orElse: () => WorkspaceKind.linked,
    ),
    status: WorkspaceStatus.values.firstWhere(
      (status) => status.name == json['status'],
      orElse: () => WorkspaceStatus.active,
    ),
    sourceBranch: _emptyToNull(json['sourceBranch']),
    reusesExistingBranch: json['reusesExistingBranch'] == true,
    isPinned: json['isPinned'] == true,
    tagIds: _stringList(json['tagIds']),
    tagNames: _stringList(json['tagNames']),
    sectionId: _emptyToNull(json['sectionId']),
    parentWorkspaceId: _emptyToNull(json['parentWorkspaceId']),
    childCount: (json['childCount'] as num?)?.toInt() ?? 0,
    archivedAt: _optionalTimestamp(json['archivedAt']),
  );
}

Map<String, Object?> _workspaceToJson(Workspace workspace) {
  return <String, Object?>{
    'id': workspace.id,
    'instanceId': workspace.instanceId ?? '',
    'hostId': workspace.hostId,
    'projectId': workspace.projectId,
    'name': workspace.name,
    'branch': workspace.branch,
    'path': workspace.path,
    'createdAt': workspace.createdAt.toUtc().toIso8601String(),
    'updatedAt': workspace.updatedAt.toUtc().toIso8601String(),
    'kind': workspace.kind.name,
    'status': workspace.status.name,
    'sourceBranch': workspace.sourceBranch,
    'reusesExistingBranch': workspace.reusesExistingBranch,
    'isPinned': workspace.isPinned,
    'tagIds': workspace.tagIds,
    'tagNames': workspace.tagNames,
    'parentWorkspaceId': workspace.parentWorkspaceId,
    'childCount': workspace.childCount,
    'archivedAt': workspace.archivedAt?.toUtc().toIso8601String(),
  };
}

WorkspaceTabRecord? _tabFromJson(Map<String, Object?> json) {
  final kind = WorkspaceTabKind.tryParse(json['kind']);
  if (kind == null) {
    return null;
  }

  return WorkspaceTabRecord(
    id: json['id'] as String,
    workspaceId: json['workspaceId'] as String,
    kind: kind,
    title: json['title'] as String,
    createdAt: DateTime.parse(json['createdAt'] as String).toUtc(),
    updatedAt: DateTime.parse(json['updatedAt'] as String).toUtc(),
    payload: _asMap(json['payload']),
  );
}

WorkspaceScratchDocument _workspaceScratchFromJson(Map<String, Object?> json) {
  final workspaceId = json['workspaceId'];
  final tabId = json['tabId'];
  final revision = json['revision'];
  final content = json['content'];
  if (workspaceId is! String ||
      tabId is! String ||
      revision is! int ||
      revision < 0 ||
      content is! String) {
    throw const FormatException('Invalid Host scratch document.');
  }
  return WorkspaceScratchDocument(
    workspaceId: workspaceId,
    tabId: tabId,
    revision: revision,
    content: content,
  );
}

Map<String, Object?> _tabToJson(WorkspaceTabRecord tab) {
  return <String, Object?>{
    'id': tab.id,
    'workspaceId': tab.workspaceId,
    'kind': tab.kind.key,
    'title': tab.title,
    'createdAt': tab.createdAt.toUtc().toIso8601String(),
    'updatedAt': tab.updatedAt.toUtc().toIso8601String(),
    'payload': tab.payload,
  };
}

List<Map<String, Object?>> _asList(Object? value) {
  if (value is List) {
    return <Map<String, Object?>>[for (final item in value) _asMap(item)];
  }
  return const <Map<String, Object?>>[];
}

Map<String, Object?> _asMap(Object? value) {
  if (value is Map<String, Object?>) {
    return value;
  }
  if (value is Map) {
    return Map<String, Object?>.from(value);
  }
  throw const FormatException(
    'Runtime workbench payload must be a JSON object.',
  );
}

List<String> _stringList(Object? value) {
  if (value is! List) {
    return const <String>[];
  }
  return <String>[
    for (final item in value)
      if (item is String) item,
  ];
}

String? _emptyToNull(Object? value) {
  if (value is! String || value.trim().isEmpty) {
    return null;
  }
  return value;
}

DateTime? _optionalTimestamp(Object? value) {
  final text = _emptyToNull(value);
  return text == null ? null : DateTime.parse(text).toUtc();
}
