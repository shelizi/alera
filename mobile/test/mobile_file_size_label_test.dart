import 'package:alera_mobile/src/features/workbench/domain/mobile_file_size_label.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('file sizes stay short and never round up to 1024 of a unit', () {
    expect(
      [
        0,
        1023,
        1024,
        13695,
        1024 * 1024 - 1,
        1024 * 1024,
        250 * 1024 * 1024,
        3 * 1024 * 1024 * 1024,
      ].map(mobileFileSizeLabel),
      [
        '0 B',
        '1023 B',
        '1.0 KB',
        '13.4 KB',
        '1.0 MB',
        '1.0 MB',
        '250 MB',
        '3.0 GB',
      ],
    );
  });

  test('transfer sizes read as the screens wrote them before', () {
    String before(int bytes) => bytes < 1024
        ? '$bytes B'
        : bytes < 1024 * 1024
        ? '${(bytes / 1024).toStringAsFixed(1)} KiB'
        : '${(bytes / (1024 * 1024)).toStringAsFixed(1)} MiB';
    for (final bytes in [
      0,
      1023,
      1024,
      13695,
      1024 * 1024 - 1,
      1024 * 1024,
      3 * 1024 * 1024 * 1024,
    ]) {
      expect(mobileBinarySizeLabel(bytes), before(bytes), reason: '$bytes');
    }
  });
}
