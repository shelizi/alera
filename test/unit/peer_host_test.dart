import 'package:alera/src/features/peer_access/domain/peer_host.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  PeerHost host(String state, {bool online = true, Object? catalog}) =>
      PeerHost.fromJson(<String, Object?>{
        'runtimeId': 'studio',
        'name': 'Studio',
        'online': online,
        'state': state,
        'catalog': catalog,
      });
  PeerHostLook look(String state) =>
      PeerHostLook.fromJson(<String, Object?>{'state': state});

  test('a computer stands by what was last heard', () {
    expect(peerHostStanding(host('new'), null), PeerHostStanding.unpaired);
    expect(
      peerHostStanding(host('new', online: false), null),
      PeerHostStanding.offline,
    );
    final confirmed = host('confirmed');
    expect(peerHostStanding(confirmed, null), PeerHostStanding.checking);
    expect(
      peerHostStanding(confirmed, look('waiting')),
      PeerHostStanding.waiting,
    );
    expect(
      peerHostStanding(confirmed, look('refusedOrOutdated')),
      PeerHostStanding.needsUpdate,
    );
    expect(
      peerHostStanding(confirmed, look('keyChanged')),
      PeerHostStanding.keyChanged,
    );
    final offering = host(
      'confirmed',
      catalog: <String, Object?>{'projects': <Object?>[]},
    );
    expect(offering.offered, 0);
    expect(peerHostStanding(offering, null), PeerHostStanding.paired);
    expect(peerHostStanding(host('removed'), null), PeerHostStanding.removed);
  });
}
