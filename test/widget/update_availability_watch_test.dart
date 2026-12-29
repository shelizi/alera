import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/theme/alera_dark_theme.dart';
import 'package:alera/src/design_system/feedback/alera_toast_host.dart';
import 'package:alera/src/features/app_menu/presentation/app_menu_actions.dart';
import 'package:alera/src/features/app_window/application/app_window_providers.dart';
import 'package:alera/src/features/app_window/domain/app_foreground.dart';
import 'package:alera/src/features/updater/application/update_controller.dart';
import 'package:alera/src/features/updater/domain/alera_update.dart';
import 'package:alera/src/features/updater/presentation/update_availability_watch.dart';
import 'package:alera/src/features/updater/presentation/update_notice_view.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  group('UpdateAvailabilityWatch', () {
    testWidgets('announces a background find once per version', (tester) async {
      final controller = _FakeUpdateController(_state());
      await _pump(tester, controller);

      expect(find.textContaining('Update 1.2.3'), findsNothing);

      controller.setState(
        _state(
          status: .available,
          latest: _latest('1.2.3'),
          message: 'Update 1.2.3 is ready to install.',
        ),
      );
      await tester.pump();
      expect(find.text('Update 1.2.3 is ready to install.'), findsOneWidget);

      // The recurring check keeps rediscovering the same release, and a toast
      // every fifteen minutes for one the user already saw is noise.
      controller.setState(_state(status: .checking));
      await tester.pump();
      controller.setState(
        _state(
          status: .available,
          latest: _latest('1.2.3'),
          message: 'Update 1.2.3 is ready to install.',
        ),
      );
      await tester.pump();
      expect(find.text('Update 1.2.3 is ready to install.'), findsOneWidget);

      controller.setState(
        _state(
          status: .manualDownloadRequired,
          latest: _latest('1.3.0'),
          message: 'Update 1.3.0 is available for manual download.',
        ),
      );
      await tester.pump();
      expect(
        find.text('Update 1.3.0 is available for manual download.'),
        findsOneWidget,
      );
    });

    testWidgets('the notice stays, installs and shows how it goes', (
      tester,
    ) async {
      final controller = _FakeUpdateController(_state());
      await _pump(tester, controller);
      controller.setState(_state(status: .available, latest: _latest('1.2.3')));
      await tester.pump();
      await tester.pump(const Duration(hours: 1));
      expect(find.text('Update 1.2.3 is ready to install.'), findsOneWidget);

      await tester.tap(find.text('Install and Restart'));
      await tester.pump();
      expect(controller.installs, 1);

      controller.setState(
        _state(
          status: .downloading,
          latest: _latest('1.2.3'),
        ).copyWith(progress: 0.42),
      );
      await tester.pump();
      expect(find.text('42%'), findsOneWidget);
      expect(
        tester
            .widget<LinearProgressIndicator>(
              find.byType(LinearProgressIndicator),
            )
            .value,
        0.42,
      );
      expect(find.text('Install and Restart'), findsNothing);

      controller.setState(
        _state(
          status: .error,
          latest: _latest('1.2.3'),
          message: 'Update installation failed: disk full',
        ),
      );
      await tester.pump();
      await tester.pump(const Duration(hours: 1));
      expect(
        find.text('Update installation failed: disk full'),
        findsOneWidget,
      );
      await tester.tap(find.text('Try Again'));
      await tester.pump();
      expect(controller.installs, 2);

      await tester.tap(find.text('Close'));
      await tester.pump();
      expect(find.byType(FilledButton), findsNothing);
    });

    testWidgets('a manual download gets no install button', (tester) async {
      final controller = _FakeUpdateController(_state());
      await _pump(tester, controller);
      controller.setState(
        _state(
          status: .manualDownloadRequired,
          latest: _latest('1.2.3'),
          message: 'Update 1.2.3 is available for manual download.',
        ),
      );
      await tester.pump();
      expect(find.textContaining('manual download'), findsOneWidget);
      expect(find.byType(FilledButton), findsNothing);
      await tester.pump(const Duration(seconds: 5));
      await tester.pump(const Duration(seconds: 1));
      expect(find.textContaining('manual download'), findsNothing);
    });

    testWidgets('a check from the menu brings the notice back', (tester) async {
      final controller = _FakeUpdateController(_state());
      await _pump(tester, controller);
      controller.setState(
        _state(
          status: .available,
          latest: _latest('1.2.3'),
          message: 'Update 1.2.3 is ready to install.',
        ),
      );
      await tester.pump();
      await tester.tap(find.text('Close'));
      await tester.pump();
      expect(find.text('Install and Restart'), findsNothing);

      await tester.tap(find.text('Menu Check'));
      await tester.pump();
      expect(find.text('Update 1.2.3 is ready to install.'), findsOneWidget);
      expect(find.text('Install and Restart'), findsOneWidget);
    });

    for (final (locale, install, saveFirst, failed, reason) in [
      (
        const Locale('zh', 'TW'),
        '安裝並重新啟動',
        'Alera 會關閉後重新開啟，請先儲存編輯中的內容。',
        '更新 1.2.3 沒有安裝成功。',
        '更新安裝失敗：disk\nfull\nAlera 仍在執行，請再試一次。',
      ),
      (
        const Locale('zh', 'CN'),
        '安装并重新启动',
        'Alera 会关闭后重新打开，请先保存正在编辑的内容。',
        '更新 1.2.3 没有安装成功。',
        '更新安装失败：disk\nfull\nAlera 仍在运行，请再试一次。',
      ),
      (
        const Locale('ja'),
        'インストールして再起動',
        'Alera はいったん終了してから再び開きます。編集中の内容を先に保存してください。',
        '更新 1.2.3 をインストールできませんでした。',
        '更新のインストールに失敗しました: disk\nfull\nAlera は引き続き動作しています。もう一度お試しください。',
      ),
    ]) {
      testWidgets('is translated to $locale', (tester) async {
        final controller = _FakeUpdateController(_state());
        await _pump(tester, controller, locale: locale);
        controller.setState(
          _state(status: .available, latest: _latest('1.2.3')),
        );
        await tester.pump();
        expect(find.text(install), findsOneWidget);
        expect(find.text(saveFirst), findsOneWidget);

        controller.setState(
          _state(status: .downloading, latest: _latest('1.2.3')),
        );
        await tester.pump();
        expect(find.text('Hide'), findsNothing);
        controller.setState(
          _state(
            status: .error,
            latest: _latest('1.2.3'),
            message:
                'Update installation failed: disk\nfull '
                'Alera is still running. Try again.',
          ),
        );
        await tester.pump();
        expect(find.text(failed), findsOneWidget);
        expect(find.text(reason), findsOneWidget);
      });
    }

    testWidgets('stays silent when there is nothing to install', (
      tester,
    ) async {
      final controller = _FakeUpdateController(_state());
      await _pump(tester, controller);

      controller.setState(
        _state(status: .notAvailable, message: 'Alera is up to date.'),
      );
      await tester.pump();
      expect(find.text('Alera is up to date.'), findsNothing);

      controller.setState(
        _state(status: .error, message: 'Update check failed: boom'),
      );
      await tester.pump();
      expect(find.text('Update check failed: boom'), findsNothing);
    });
  });
}

Future<void> _pump(
  WidgetTester tester,
  _FakeUpdateController controller, {
  Locale? locale,
}) async {
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        aleraUpdateControllerProvider.overrideWith(() => controller),
        appForegroundProvider.overrideWithValue(_HiddenForeground()),
      ],
      child: MaterialApp(
        theme: buildAleraDarkTheme(),
        locale: locale,
        supportedLocales: supportedAleraLocales,
        localizationsDelegates: const <LocalizationsDelegate<dynamic>>[
          AleraLocalizationsDelegate(),
          ...GlobalMaterialLocalizations.delegates,
        ],
        home: Scaffold(
          body: Consumer(
            builder: (context, ref, _) => TextButton(
              onPressed: () => checkForUpdatesFromAppMenu(context, ref),
              child: const Text('Menu Check'),
            ),
          ),
        ),
        // Above the navigator, as the app mounts it.
        builder: (context, child) => UpdateAvailabilityWatch(
          child: Stack(
            children: <Widget>[
              child!,
              const AleraToastHost(primary: true, notice: UpdateNoticeView()),
            ],
          ),
        ),
      ),
    ),
  );
  await tester.pump();
}

/// Reports a hidden window so mounting the watch does not start a real check.
class _HiddenForeground implements AppForeground {
  @override
  bool get isForeground => false;

  @override
  Stream<bool> get changes => const Stream<bool>.empty();

  @override
  void dispose() {}
}

AleraUpdateState _state({
  AleraUpdateStatus status = AleraUpdateStatus.idle,
  AleraUpdateInfo? latest,
  String? message,
}) {
  return AleraUpdateState(
    status: status,
    config: AleraUpdateConfig(
      archiveUrl: Uri.parse('https://example.com/app-archive.json'),
      releasePageUrl: Uri.parse('https://example.com/releases'),
      channel: .stable,
      autoInstallEnabled: true,
      signedRelease: true,
    ),
    latest: latest,
    message: message,
    progress: 0,
  );
}

AleraUpdateInfo _latest(String version) {
  return AleraUpdateInfo(
    version: version,
    shortVersion: 123,
    date: '2026-05-25',
    mandatory: false,
    url: Uri.parse('https://example.com/alera.zip'),
    platform: 'macos',
    changes: const <String>[],
  );
}

class _FakeUpdateController(final AleraUpdateState _seed)
    extends AleraUpdateController {
  @override
  AleraUpdateState build() => _seed;

  void setState(AleraUpdateState next) {
    state = next;
  }

  int installs = 0;

  @override
  Future<void> installLatest() async => installs++;

  @override
  Future<void> checkForUpdates() async {}
}
