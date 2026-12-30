import 'package:alera/src/features/peer_access/domain/peer_access_status.dart';
import 'package:alera/src/features/peer_access/infra/runtime_peer_access_repository.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'peer_access_providers.g.dart';

@Riverpod(keepAlive: true)
RuntimePeerAccessRepository peerAccessRepository(Ref ref) {
  return RuntimePeerAccessRepository(
    ref.watch(runtimeHostClientProvider),
    coalescer: ref.watch(runtimeChangeCoalescerProvider),
  );
}

@Riverpod(keepAlive: true)
Stream<PeerAccessStatus> peerAccessStatus(Ref ref) {
  return ref.watch(peerAccessRepositoryProvider).watchStatus();
}
