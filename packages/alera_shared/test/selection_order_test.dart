import 'package:alera_shared/selection_order.dart';
import 'package:test/test.dart';

void main() {
  test(
    'sorts by normalized name, exact name, then id without mutating input',
    () {
      final values = <_NamedValue>[
        const _NamedValue('zulu', 'zulu'),
        const _NamedValue('alera-lower', 'alera'),
        const _NamedValue('orca', 'Orca'),
        const _NamedValue('alera-upper', 'Alera'),
        const _NamedValue('alera-first', 'Alera'),
      ];

      final sorted = sortByNameThenId(
        values,
        nameOf: (value) => value.name,
        idOf: (value) => value.id,
      );

      expect(sorted.map((value) => value.id), <String>[
        'alera-first',
        'alera-upper',
        'alera-lower',
        'orca',
        'zulu',
      ]);
      expect(values.map((value) => value.id), <String>[
        'zulu',
        'alera-lower',
        'orca',
        'alera-upper',
        'alera-first',
      ]);
    },
  );
}

class const _NamedValue(this.id, this.name) {
  final String id;
  final String name;
}
