import 'dart:convert';
import 'dart:typed_data';

import 'package:alera_mobile/src/features/runtime/infra/mobile_binary_output_payload.dart';
import 'package:test/test.dart';

void main() {
  test('typed frame uses its original payload buffer and respects offsets', () {
    final storage = Uint8List.fromList([99, 99, 0, 2, 97, 98, 1, 2, 3, 99]);
    final frame = Uint8List.sublistView(storage, 2, 9);
    final output = decodeMobileBinaryOutput(frame)!;
    expect(output.sessionId, 'ab');
    expect(output.data, [1, 2, 3]);
    expect(output.data.offsetInBytes, frame.offsetInBytes + 4);
    // Verify the view, not just equal contents. This mutation is test-only;
    // the production transport does not reuse or mutate a delivered frame.
    storage[6] = 42;
    expect(output.data.first, 42);
  });

  test('generic list is normalized and its payload remains stable', () {
    final frame = <int>[0, 2, ...utf8.encode('id'), 1, 2];
    final output = decodeMobileBinaryOutput(frame)!;
    frame[4] = 99;
    expect(output.sessionId, 'id');
    expect(output.data, [1, 2]);
  });

  test('malformed lengths and empty identifiers are rejected', () {
    expect(decodeMobileBinaryOutput([]), isNull);
    expect(decodeMobileBinaryOutput([0]), isNull);
    expect(decodeMobileBinaryOutput([0, 0, 42]), isNull);
    expect(decodeMobileBinaryOutput([0, 3, 97, 98]), isNull);
  });
}
