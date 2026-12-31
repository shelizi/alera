import 'package:alera_shared/log_redaction.dart';
import 'package:test/test.dart';

void main() {
  setUp(resetRegisteredLogSecrets);
  tearDown(resetRegisteredLogSecrets);

  group('registerLogSecret', () {
    test('trims whitespace before checking minimum length', () {
      registerLogSecret('   abcdefg   ');
      expect(redactLogText('value abcdefg'), 'value abcdefg');

      registerLogSecret('   12345678   ');
      expect(redactLogText('value 12345678'), 'value $kRedactedPlaceholder');
    });

    test('masks repeated occurrences and clears on reset', () {
      const secret = 'repeated-secret-token';
      registerLogSecret(secret);

      expect(
        redactLogText('$secret then $secret'),
        '$kRedactedPlaceholder then $kRedactedPlaceholder',
      );

      resetRegisteredLogSecrets();
      expect(redactLogText(secret), secret);
    });
  });

  group('redactLogText', () {
    test('masks api-key, passwd, and case-insensitive names', () {
      final redacted = redactLogText('API-KEY=mysecret123 passwd: topsecret9');

      expect(
        redacted,
        'API-KEY=$kRedactedPlaceholder passwd=$kRedactedPlaceholder',
      );
    });

    test('masks the credential after an authorization scheme', () {
      for (final scheme in ['Basic', 'basic', 'Token', 'Negotiate']) {
        expect(
          redactLogText('Authorization: $scheme dXNlcjpwYXNz next'),
          'Authorization=$kRedactedPlaceholder next',
        );
      }
      expect(redactLogText('a basic setup'), 'a basic setup');
    });

    test('masks single-token authorization header values', () {
      final redacted = redactLogText('Authorization: dXNlcjpwYXNz');

      expect(redacted, 'Authorization=$kRedactedPlaceholder');
    });
  });
}
