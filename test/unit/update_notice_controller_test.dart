import 'package:alera/src/features/updater/application/update_controller.dart';
import 'package:alera/src/features/updater/application/update_notice_controller.dart';
import 'package:alera/src/features/updater/domain/alera_update.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  late _Updates updates;
  late ProviderContainer container;

  AleraUpdateNotice? notice() =>
      container.read(aleraUpdateNoticeControllerProvider);
  AleraUpdateNoticeController controller() =>
      container.read(aleraUpdateNoticeControllerProvider.notifier);
  Future<void> put(
    AleraUpdateStatus status, {
    String? version,
    String? message,
    double progress = 0,
  }) async {
    updates.put(status, version: version, message: message, progress: progress);
    await container.pump();
  }

  setUp(() {
    updates = _Updates();
    container = ProviderContainer(
      overrides: [aleraUpdateControllerProvider.overrideWith(() => updates)],
    );
    addTearDown(container.dispose);
    container.listen(aleraUpdateNoticeControllerProvider, (_, _) {});
  });

  test('stays through the recurring checks until it is dismissed', () async {
    await put(.available, version: '1.2.3');
    expect(notice()?.phase, AleraUpdateNoticePhase.ready);

    await put(.checking);
    expect(notice()?.version, '1.2.3');
    await put(.error, message: 'Update check failed: offline');
    expect(notice()?.phase, AleraUpdateNoticePhase.ready);

    controller().dismiss();
    await put(.checking);
    await put(.available, version: '1.2.3');
    expect(notice(), isNull);

    await put(.available, version: '1.2.4');
    expect(notice()?.version, '1.2.4');
  });

  test('does not offer an update that needs a manual download', () async {
    await put(.manualDownloadRequired, version: '1.2.3');
    expect(notice(), isNull);
    expect(controller().reveal(), isFalse);

    await put(.available, version: '1.2.3');
    await put(.manualDownloadRequired, version: '1.2.3');
    expect(notice(), isNull);
  });

  test('follows the installation up to the restart', () async {
    await put(.available, version: '1.2.3');
    await controller().install();
    expect(updates.installs, 1);

    await put(.downloading, version: '1.2.3', progress: 0.42);
    expect(notice()?.phase, AleraUpdateNoticePhase.downloading);
    expect(notice()?.progress, 0.42);
    await put(.applying, version: '1.2.3');
    expect(notice()?.phase, AleraUpdateNoticePhase.applying);
    await put(.downloaded, version: '1.2.3');
    expect(notice()?.phase, AleraUpdateNoticePhase.restarting);
  });

  test('keeps a failure until the user tries again', () async {
    await put(.available, version: '1.2.3');
    await controller().install();
    await put(.downloading, version: '1.2.3');
    await put(.error, version: '1.2.3', message: 'no space left');
    expect(notice()?.phase, AleraUpdateNoticePhase.failed);
    expect(notice()?.failure, 'no space left');

    await put(.checking);
    await put(.available, version: '1.2.3');
    expect(notice()?.failure, 'no space left');

    await controller().install();
    expect(updates.installs, 2);
  });

  test('a hidden installation reappears when it fails', () async {
    await put(.available, version: '1.2.3');
    await controller().install();
    await put(.downloading, version: '1.2.3');
    controller().dismiss();
    await put(.downloading, version: '1.2.3', progress: 0.5);
    expect(notice(), isNull);

    await put(.error, version: '1.2.3', message: 'broken');
    expect(notice()?.phase, AleraUpdateNoticePhase.failed);
  });

  test('installs after a running check instead of doing nothing', () async {
    await put(.available, version: '1.2.3');
    await put(.checking);
    await controller().install();
    expect(updates.installs, 0);
    expect(notice()?.phase, AleraUpdateNoticePhase.preparing);

    await put(.available, version: '1.2.4');
    await pumpEventQueue();
    expect(updates.installs, 1);
    expect(notice()?.version, '1.2.4');
  });

  test('checks again when the release was lost', () async {
    await put(.available, version: '1.2.3');
    await put(.error, message: 'Update check failed: offline');
    await controller().install();
    expect(updates.checks, 1);
    expect(updates.installs, 0);

    await put(.error, message: 'Update check failed: still offline');
    expect(notice()?.phase, AleraUpdateNoticePhase.failed);
    expect(notice()?.failure, 'Update check failed: still offline');
  });

  test('an explicit check shows a dismissed version again', () async {
    await put(.available, version: '1.2.3');
    controller().dismiss();
    expect(controller().reveal(), isTrue);
    expect(notice()?.phase, AleraUpdateNoticePhase.ready);
  });

  test('an installation from the settings does not open the notice', () async {
    await put(.available, version: '1.2.3');
    controller().dismiss();
    await put(.downloading, version: '1.2.3');
    await put(.error, version: '1.2.3', message: 'broken');
    expect(notice(), isNull);
  });
}

class _Updates extends AleraUpdateController {
  int installs = 0;
  int checks = 0;

  @override
  AleraUpdateState build() => _state(.idle);

  void put(
    AleraUpdateStatus status, {
    String? version,
    String? message,
    double progress = 0,
  }) => state = _state(
    status,
    version: version,
    message: message,
    progress: progress,
  );

  @override
  Future<void> installLatest() async => installs++;

  @override
  Future<void> checkForUpdates() async => checks++;
}

AleraUpdateState _state(
  AleraUpdateStatus status, {
  String? version,
  String? message,
  double progress = 0,
}) => AleraUpdateState(
  status: status,
  config: AleraUpdateConfig(
    archiveUrl: Uri.parse('https://example.com/app-archive.json'),
    releasePageUrl: Uri.parse('https://example.com/releases'),
    channel: .stable,
    autoInstallEnabled: true,
    signedRelease: true,
  ),
  latest: version == null
      ? null
      : AleraUpdateInfo(
          version: version,
          shortVersion: 1,
          date: '2026-12-29',
          mandatory: false,
          url: Uri.parse('https://example.com/alera.zip'),
          platform: 'macos',
          changes: const <String>[],
        ),
  message: message,
  progress: progress,
);
