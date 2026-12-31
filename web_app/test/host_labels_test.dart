import 'package:alera_web/src/features/hosts/domain/host_labels.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('only Hosts that share a name show the end of their id', () {
    expect(
      hostLabels([
        (id: 'aaaaaaaa-0001-1a2b', name: 'Studio'),
        (id: 'bbbbbbbb-0002-9c8d', name: 'studio '),
        (id: 'cccccccc-0003-9c8d', name: 'Laptop'),
      ]),
      {
        'aaaaaaaa-0001-1a2b': 'Studio (1A2B)',
        'bbbbbbbb-0002-9c8d': 'studio (9C8D)',
        'cccccccc-0003-9c8d': 'Laptop',
      },
    );
  });

  test('ids that end alike show as much as is needed', () {
    expect(
      hostLabels([(id: 'x15555', name: 'PC'), (id: 'x25555', name: 'PC')]),
      {'x15555': 'PC (15555)', 'x25555': 'PC (25555)'},
    );
  });
}
