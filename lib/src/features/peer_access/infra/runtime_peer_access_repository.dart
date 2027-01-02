import 'dart:async';

import 'package:alera/src/features/peer_access/domain/peer_access_status.dart';
import 'package:alera/src/features/peer_access/domain/peer_host.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:alera/src/shared/infra/runtime/runtime_change_coalescer.dart';
import 'package:alera/src/shared/infra/runtime/runtime_snapshot_stream.dart';

// The status lists projects and Agents too.
const Set<String> _peerAccessEventNames = <String>{
  'peerAccessChanged',
  'projectsChanged',
  'agentProfilesChanged',
  'mobileRelayChanged',
  'privateCloudChanged',
  'aleraAccountChanged',
};

class RuntimePeerAccessRepository(
  final RuntimeHostClient _client, {
  RuntimeChangeCoalescer? coalescer,
}) {
  this : _coalescer = coalescer ?? RuntimeChangeCoalescer();

  final RuntimeChangeCoalescer _coalescer;

  /// Something changed that the list of other computers may depend on.
  Stream<void> get changes => _client.runtimeEvents.where(
    (event) =>
        event.name == aleraRuntimeHostConnectedEvent ||
        _peerAccessEventNames.contains(event.name),
  );

  Future<PeerAccessStatus> status() async {
    final payload = await _client.runtimeRequest('peerAccess.status');
    return PeerAccessStatus.fromJson(_mapFromPayload(payload));
  }

  Stream<PeerAccessStatus> watchStatus() {
    late final StreamController<PeerAccessStatus> controller;
    StreamSubscription<PeerAccessStatus>? sub;
    controller = StreamController<PeerAccessStatus>(
      onListen: () {
        sub =
            runtimeSnapshotStream(
              client: _client,
              eventNames: _peerAccessEventNames,
              readSnapshot: status,
              coalesceKey: 'peerAccessStatus',
              coalescer: _coalescer,
              onReadFailure: (failure) {
                if (!controller.isClosed) {
                  controller.addError(failure.error);
                }
              },
            ).listen(
              controller.add,
              onError: controller.addError,
              onDone: controller.close,
            );
      },
      onCancel: () => sub?.cancel(),
    );
    return controller.stream;
  }

  /// An empty name goes back to the one of the system.
  Future<PeerAccessStatus> setName(String name) async {
    final payload = await _client.runtimeRequest(
      'peerAccess.setName',
      <String, Object?>{'name': name},
    );
    return PeerAccessStatus.fromJson(_mapFromPayload(payload));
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

  // The asking side. Connecting and looking cross the relay, which takes
  // longer than a request the Host answers by itself.
  Future<PeerHostList> hosts() async =>
      PeerHostList.fromJson(await _peerHosts('peerHosts.list'));

  Future<PeerPairingAsk> connect(String runtimeId) async =>
      PeerPairingAsk.fromJson(
        await _peerHosts('peerHosts.connect', {'runtimeId': runtimeId}),
      );

  Future<void> confirm(PeerPairingAsk ask, {required bool agreed}) async {
    await _peerHosts('peerHosts.confirm', {
      'requestId': ask.requestId,
      'code': ask.code,
      'agreed': agreed,
    });
  }

  Future<PeerHostLook> look(String runtimeId) async => PeerHostLook.fromJson(
    await _peerHosts('peerHosts.refresh', {'runtimeId': runtimeId}),
  );

  Future<void> forgetHost(String runtimeId) async {
    await _peerHosts('peerHosts.forget', {'runtimeId': runtimeId});
  }

  Future<Map<String, Object?>> _peerHosts(
    String request, [
    Map<String, Object?> payload = const <String, Object?>{},
  ]) async => _mapFromPayload(
    await _client.runtimeRequest(request, payload, const Duration(seconds: 70)),
  );
}

Map<String, Object?> _mapFromPayload(Object? payload) {
  if (payload is Map) {
    return Map<String, Object?>.from(payload);
  }
  throw const FormatException(
    'Runtime peer access payload must be a JSON object.',
  );
}
