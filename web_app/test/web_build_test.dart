import 'package:alera_web/src/features/version/domain/web_build.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test('a build without parameters claims nothing', () {
    final build = WebBuild.fromParameters();
    expect(build.version, isNull);
    expect(build.shortCommit, isNull);
    expect(build.builtAt, isNull);
    expect(build.isSameAs(.utc(2026, 12, 31)), isNull);
  });

  test('the parameters of a build are read', () {
    final build = WebBuild.fromParameters(
      version: '1.33.0',
      commit: '91CFEB8BD0000000000000000000000000000000',
      builtAt: '2026-12-31T08:30:00Z',
    );
    expect(build.version, '1.33.0');
    expect(build.shortCommit, '91cfeb8');
    expect(build.builtAt, DateTime.utc(2026, 12, 31, 8, 30));
  });

  test('parameters that make no sense are left out', () {
    final build = WebBuild.fromParameters(
      version: ' ',
      commit: 'unknown',
      builtAt: '2026-12-31T08:30:00',
    );
    expect(build.version, isNull);
    expect(build.shortCommit, isNull);
    expect(build.builtAt, isNull, reason: 'it does not name its time zone');
    expect(WebBuild.fromParameters(builtAt: 'today').builtAt, isNull);
  });

  test('the build of the server is known from its version file', () {
    final time = servedBuildTime({
      'version': '1.33.0',
      'build_number': '2026-12-31T08:30:00Z',
    });
    expect(time, DateTime.utc(2026, 12, 31, 8, 30));
    for (final other in <Object?>[
      null,
      'text',
      const <String, Object?>{'version': '0.1.0'},
      const <String, Object?>{'build_number': '362'},
      const <String, Object?>{'build_number': 362},
    ]) {
      expect(servedBuildTime(other), isNull, reason: '$other');
    }
  });

  test('the open page is compared with the server by build time', () {
    final build = WebBuild.fromParameters(builtAt: '2026-12-31T08:30:00Z');
    expect(build.isSameAs(.utc(2026, 12, 31, 8, 30)), isTrue);
    expect(build.isSameAs(.utc(2026, 12, 31, 9)), isFalse);
    expect(build.isSameAs(.utc(2026, 12, 30)), isFalse);
    expect(build.isSameAs(null), isNull);
  });
}
