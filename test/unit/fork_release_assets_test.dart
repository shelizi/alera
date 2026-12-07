import 'dart:io';

import 'package:archive/archive.dart';
import 'package:crypto/crypto.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:path/path.dart' as p;
import 'package:yaml/yaml.dart';

void main() {
  final bash = Platform.isWindows
      ? r'C:\Program Files\Git\bin\bash.exe'
      : 'bash';
  final script = File('tool/release/verify_fork_release_assets.sh').absolute;
  late Directory directory;

  void asset(String name, List<int> bytes) {
    File(p.join(directory.path, name)).writeAsBytesSync(bytes);
    File(p.join(directory.path, '$name.sha256'))
        .writeAsStringSync('${sha256.convert(bytes)}  $name\n');
  }

  ProcessResult verify({String mobile = '4.5.6', String mode = 'manual', String scope = 'all'}) => Process.runSync(bash, <String>[
    script.path.replaceAll(r'\', '/'),
    directory.path.replaceAll(r'\', '/'),
    '1.2.3',
    mobile,
    mode,
    scope,
  ]);

  void removeAndroid() {
    File(p.join(directory.path, 'alera-4.5.6-android.apk')).deleteSync();
    File(p.join(directory.path, 'alera-4.5.6-android.apk.sha256')).deleteSync();
  }

  setUp(() {
    directory = Directory.systemTemp.createTempSync('alera-fork-release-');
    final archive = Archive()
      ..addFile(ArchiveFile('payload.txt', 3, <int>[1, 2, 3]));
    final zip = ZipEncoder().encode(archive);
    asset('alera-1.2.3-windows-x64.zip', zip);
    asset(
      'alera-1.2.3-macos-arm64.tar.gz',
      GZipEncoder().encode(TarEncoder().encode(archive)),
    );
    asset('alera-4.5.6-android.apk', zip);
  });

  tearDown(() => directory.deleteSync(recursive: true));

  test('requires all native jobs before fork publication', () {
    final workflow = loadYaml(
      File('.github/workflows/fork-windows-release.yml').readAsStringSync(),
    ) as YamlMap;
    final jobs = workflow['jobs'] as YamlMap;
    final publish = jobs['publish'] as YamlMap;
    expect(
      publish['needs'],
      containsAll(<String>[
        'check-unix-runtime',
        'build-windows',
        'build-macos',
        'build-android',
      ]),
    );
    expect(
      jobs['build-android']['uses'],
      './.github/workflows/fork-android-release.yml',
    );
    expect(jobs['build-windows']['needs'], 'check-unix-runtime');
    expect(jobs['build-macos']['needs'], 'check-unix-runtime');
    expect(
      publish['env']['ANDROID_TARGET_SHA'],
      contains('needs.build-android.outputs.target_sha'),
    );
    expect(
      publish['env']['MOBILE_TAG'],
      contains('needs.build-android.outputs.mobile_tag'),
    );
  });

  test('desktop-only dispatch requires successful native jobs and skipped Android', () {
    final workflow = loadYaml(
      File('.github/workflows/fork-windows-release.yml').readAsStringSync(),
    ) as YamlMap;
    final desktopOnly = workflow['on']['workflow_dispatch']['inputs']['desktop_only'];
    expect(desktopOnly['type'], 'boolean');
    expect(desktopOnly['default'], false);
    final jobs = workflow['jobs'] as YamlMap;
    expect(jobs['build-android']['if'], contains('inputs.desktop_only'));
    final publish = jobs['publish'] as YamlMap;
    final condition = publish['if'] as String;
    for (final job in ['check-unix-runtime', 'build-windows', 'build-macos']) {
      expect(condition, contains("needs.$job.result == 'success'"));
    }
    expect(condition, contains("needs.build-android.result == 'success'"));
    expect(condition, contains("inputs.desktop_only && needs.build-android.result == 'skipped'"));
    expect(condition, contains('!cancelled()'));
    final download = (publish['steps'] as YamlList).cast<YamlMap>().singleWhere(
      (step) => step['name'] == 'Download Android APK',
    );
    expect(download['if'], "env.DESKTOP_ONLY != 'true'");
  });

  test('accepts an explicit desktop-only release without APK files', () {
    removeAndroid();
    final result = verify(mobile: '', scope: 'desktop');
    expect(result.exitCode, 0, reason: result.stderr.toString());
  });

  test('accepts signed desktop-only assets and verifies every archive', () {
    removeAndroid();
    final archive = Archive()
      ..addFile(ArchiveFile('payload.txt', 3, <int>[1, 2, 3]));
    asset('alera-1.2.3-macos-arm64.zip', ZipEncoder().encode(archive));
    for (final platform in ['windows-x64', 'macos-arm64']) {
      for (final type in ['update-index', 'release']) {
        File(p.join(directory.path, 'alera-classic-$platform-$type.json'))
            .writeAsStringSync('{}');
      }
    }
    final result = verify(mobile: '', mode: 'classic', scope: 'desktop');
    expect(result.exitCode, 0, reason: result.stderr.toString());
  });

  test('desktop-only verification rejects stale Android assets', () {
    final result = verify(mobile: '', scope: 'desktop');
    expect(result.exitCode, isNot(0));
    expect(result.stdout, contains('Expected 4 release files'));
  });

  test('desktop-only verification rejects missing desktop files', () {
    removeAndroid();
    File(p.join(directory.path, 'alera-1.2.3-windows-x64.zip')).deleteSync();
    final result = verify(mobile: '', scope: 'desktop');
    expect(result.exitCode, isNot(0));
    expect(result.stdout, contains('Missing alera-1.2.3-windows-x64.zip'));
  });

  test('desktop-only verification rejects a nonempty mobile version', () {
    final result = verify(scope: 'desktop');
    expect(result.exitCode, isNot(0));
    expect(result.stderr, contains('must not include a mobile version'));
  });

  test('rejects an unknown release scope', () {
    final result = verify(scope: 'unknown');
    expect(result.exitCode, isNot(0));
    expect(result.stderr, contains('Unknown fork release scope'));
  });

  test('accepts complete desktop and APK release assets', () {
    final result = verify();
    expect(result.exitCode, 0, reason: result.stderr.toString());
  });

  test('rejects desktop-only publication', () {
    File(p.join(directory.path, 'alera-4.5.6-android.apk')).deleteSync();
    final result = verify();
    expect(result.exitCode, isNot(0));
    expect(result.stdout, contains('Missing alera-4.5.6-android.apk'));
  });

  test('rejects a corrupted APK before publication', () {
    File(p.join(directory.path, 'alera-4.5.6-android.apk'))
        .writeAsBytesSync(<int>[9, 8, 7]);
    final result = verify();
    expect(result.exitCode, isNot(0));
    expect(result.stdout, contains('FAILED'));
  });

  test('rejects unexpected stale assets', () {
    File(p.join(directory.path, 'old.apk')).writeAsStringSync('old build');
    final result = verify();
    expect(result.exitCode, isNot(0));
    expect(result.stdout, contains('Expected 6 release files'));
  });
}
