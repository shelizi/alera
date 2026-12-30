import 'dart:async';

import 'package:alera/src/features/peer_access/domain/peer_access_status.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_change_coalescer.dart';
import 'package:alera/src/shared/infra/runtime/runtime_snapshot_stream.dart';

const Set<String> _peerAccessEventNames = <String>{'peerAccessChanged'};

class RuntimePeerAccessRepository(
  final RuntimeHostClient _client, {
  RuntimeChangeCoalescer? coalescer,
}) {
  this : _coalescer = coalescer ?? RuntimeChangeCoalescer();

  final RuntimeChangeCoalescer _coalescer;

  Future<PeerAccessStatus> status() async {
    final payload = await _client.runtimeRequest('peerAccess.status');
    return PeerAccessStatus.fromJson(_mapFromPayload(payload));
  }

  Stream<PeerAccessStatus> watchStatus() {
    return runtimeSnapshotStream(
      client: _client,
      eventNames: _peerAccessEventNames,
      readSnapshot: status,
      coalesceKey: 'peerAccessStatus',
      coalescer: _coalescer,
    );
  }

  Future<List<PeerAuditRecord>> audit() async {
    final payload = await _client.runtimeRequest('peerAccess.audit');
    final map = _mapFromPayload(payload);
    final rawItems = map['items'];
    if (rawItems is! List) {
      return const <PeerAuditRecord>[];
    }
    return List<PeerAuditRecord>.unmodifiable(
      rawItems.whereType<Map>().map(
        (item) => PeerAuditRecord.fromJson(Map<String, Object?>.from(item)),
      ),
    );
  }

  Future<PeerAccessMutationResult> update({
    required PeerAccessSettings expected,
    required PeerAccessSettings settings,
    PeerActiveWorkDecision? activeWork,
  }) async {
    final payload = await _client.runtimeRequest(
      'peerAccess.update',
      <String, Object?>{
        'expected': expected.toJson(),
        'settings': settings.toJson(),
        if (activeWork != null) 'activeWork': activeWork.wireName,
      },
    );
    return PeerAccessMutationResult.fromJson(_mapFromPayload(payload));
  }

  Future<PeerAccessStatus> answer({
    required String requestId,
    required String code,
    required bool agreed,
  }) async {
    final payload = await _client.runtimeRequest(
      'peerAccess.answer',
      <String, Object?>{'requestId': requestId, 'code': code, 'agreed': agreed},
    );
    return PeerAccessStatus.fromJson(_mapFromPayload(payload));
  }

  Future<PeerAccessStatus> limitSource({
    required String runtimeId,
    required Set<String>? projectIds,
    required Set<String>? profileIds,
  }) async {
    final payload = await _client.runtimeRequest(
      'peerAccess.limitSource',
      <String, Object?>{
        'runtimeId': runtimeId,
        'projectIds': projectIds == null ? null : (projectIds.toList()..sort()),
        'profileIds': profileIds == null ? null : (profileIds.toList()..sort()),
      },
    );
    return PeerAccessStatus.fromJson(_mapFromPayload(payload));
  }

  Future<PeerAccessMutationResult> revoke({
    required String runtimeId,
    PeerActiveWorkDecision? activeWork,
  }) async {
    final payload = await _client.runtimeRequest(
      'peerAccess.revoke',
      <String, Object?>{
        'runtimeId': runtimeId,
        if (activeWork != null) 'activeWork': activeWork.wireName,
      },
    );
    return PeerAccessMutationResult.fromJson(_mapFromPayload(payload));
  }

  Future<PeerAccessMutationResult> forgetSource({
    required String runtimeId,
    PeerActiveWorkDecision? activeWork,
  }) async {
    final payload = await _client.runtimeRequest(
      'peerAccess.forgetSource',
      <String, Object?>{
        'runtimeId': runtimeId,
        if (activeWork != null) 'activeWork': activeWork.wireName,
      },
    );
    return PeerAccessMutationResult.fromJson(_mapFromPayload(payload));
  }
}

Map<String, Object?> _mapFromPayload(Object? payload) {
  if (payload is Map) {
    return Map<String, Object?>.from(payload);
  }
  throw const FormatException(
    'Runtime peer access payload must be a JSON object.',
  );
}
