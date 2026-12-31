import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_theme.dart';
import 'package:alera_web/src/features/version/domain/web_build.dart';
import 'package:alera_web/src/features/version/presentation/version_info.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'sidebar_fixture.dart';

const _same = 'This page is the version on the server.';
const _other =
    'The server has another version of this page, built {time}. Reload the page to use it.';

class _Host(final Map<String, Object?>? status) extends FixtureClient {
  this : super(snapshotOf(projects: const [], workspaces: const []));

  @override
  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async {
    expect(type, 'status.get');
    return status ?? (throw StateError('refused'));
  }
}

final _built = DateTime.utc(2026, 12, 31, 8, 30);
final _page = WebBuild(
  version: '1.33.0',
  commit: '91cfeb8bd0000000000000000000000000000000',
  builtAt: _built,
);

void main() {
  Future<void> show(
    WidgetTester tester, {
    WebBuild? page,
    Map<String, Object?>? status = const {'runtimeHostVersion': '1.33.1'},
    Future<DateTime?> Function()? served,
    Locale locale = const Locale('en'),
  }) async {
    tester.view.physicalSize = const Size(320, 740);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    await tester.pumpWidget(
      ProviderScope(
        overrides: fixtureOverrides(_Host(status)),
        child: MaterialApp(
          theme: buildAleraWebTheme(),
          locale: locale,
          supportedLocales: mobileSupportedLocales,
          localizationsDelegates: GlobalMaterialLocalizations.delegates,
          home: Scaffold(
            body: AlertDialog(
              scrollable: true,
              content: VersionInfo(
                runtimeId: fixtureHost,
                page: page ?? _page,
                readServed: served ?? () async => _built,
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('shows the build in the time zone of the user', (tester) async {
    await show(tester);
    final local = _built.toLocal();
    const text = DefaultMaterialLocalizations();
    expect(find.text('1.33.0'), findsOneWidget);
    expect(find.text('91cfeb8'), findsOneWidget);
    expect(
      find.text(
        '${text.formatShortDate(local)} '
        '${text.formatTimeOfDay(.fromDateTime(local))}',
      ),
      findsOneWidget,
    );
    expect(find.text('1.33.1'), findsOneWidget);
    expect(find.text(_same), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('says that the server has another build', (tester) async {
    await show(
      tester,
      served: () async => _built.add(const Duration(hours: 2)),
    );
    expect(find.textContaining('Reload the page'), findsOneWidget);
    expect(find.text(_same), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('says nothing about a server that does not answer', (
    tester,
  ) async {
    for (final served in <Future<DateTime?> Function()>[
      () async => null,
      () async => throw StateError('offline'),
    ]) {
      await tester.pumpWidget(const SizedBox());
      await show(tester, served: served);
      expect(find.text(_same), findsNothing);
      expect(find.textContaining('Reload the page'), findsNothing);
      expect(tester.takeException(), isNull);
    }
  });

  testWidgets('a build without parameters is a development version', (
    tester,
  ) async {
    var asked = false;
    await show(
      tester,
      page: const WebBuild(),
      status: null,
      served: () async {
        asked = true;
        return _built;
      },
    );
    expect(find.text('Development Version'), findsOneWidget);
    // The commit, the build time and the Host that refused to answer.
    expect(find.text('Unknown'), findsNWidgets(3));
    expect(asked, isFalse);
    expect(tester.takeException(), isNull);
  });

  testWidgets('fits a phone in every language', (tester) async {
    for (final locale in mobileSupportedLocales) {
      await tester.pumpWidget(const SizedBox());
      await show(
        tester,
        locale: locale,
        served: () async => _built.add(const Duration(days: 1)),
      );
      for (final label in ['Web App Version', 'Build Time', 'Host Version']) {
        final text = translateWeb(locale, label);
        if (locale.languageCode != 'en') expect(text, isNot(label));
        expect(find.text(text), findsOneWidget);
      }
      final other = translateWeb(locale, _other);
      if (locale.languageCode != 'en') expect(other, isNot(_other));
      expect(find.textContaining(other.split('{time}').last), findsOneWidget);
      expect(tester.takeException(), isNull);
    }
  });
}
