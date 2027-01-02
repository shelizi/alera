import 'package:alera/src/features/external_agents/domain/external_access.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('reads only the deny patterns that are text', () {
    final access = ExternalAccess.fromJson(<String, Object?>{
      'denyGlobs': <Object?>['*.secret', 3, null, 'private/**'],
    });

    expect(access.denyGlobs, <String>['*.secret', 'private/**']);
  });
}
