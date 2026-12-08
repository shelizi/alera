import 'dart:async';

import 'package:alera/src/core/diagnostics/sentry_dsn.dart';
import 'package:alera/src/features/diagnostics/infra/crash_reporting.dart';
import 'package:alera/src/features/runtime_host/application/runtime_host_settings_config.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/platform/runtime_host/runtime_host_transport_errors.dart';
import 'package:alera/src/shared/infra/logging/log_redaction.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:sentry/sentry.dart';

void main() {
  setUp(() {
    CrashReporting.resetForTesting();
    resetRegisteredLogSecrets();
  });

  tearDown(() {
    CrashReporting.resetForTesting();
    resetRegisteredLogSecrets();
  });

  test('reporting is disabled by default', () {
    expect(CrashReporting.isEnabled, isFalse);
    expect(kAleraDesktopSentryDsn, isEmpty);
  });

  test('legacy desktop preference cannot enable reporting in Host configure', () {
    final config = terminalHostConfigFor(
      TerminalSettings.defaults,
      crashReporting: true,
    );
    expect(config.crashReporting, isFalse);
    expect(config.toJson()['crashReporting'], isFalse);
    expect(config.scrollbackBytes, TerminalSettings.defaults.hostScrollbackBytes);
  });

  test('drops every event while reporting is off', () {
    final event = SentryEvent(message: SentryMessage('boom'));

    expect(CrashReporting.filterEvent(event), isNull);
  });

  test('legacy opt-in cannot enable third-party reporting', () {
    CrashReporting.setEnabled(true);
    final event = SentryEvent(message: SentryMessage('boom'));

    expect(CrashReporting.isEnabled, isFalse);
    expect(CrashReporting.filterEvent(event), isNull);
  });

  test('adds canonical app and unavailable runtime version context', () {
    CrashReporting.configureAppVersion(version: '0.64.0', build: '112');

    final event = CrashReporting.previewEventForTesting(SentryEvent());

    expect(event!.tags, containsPair('surface', 'desktop'));
    expect(event.tags, containsPair('app_version', '0.64.0'));
    expect(event.tags, containsPair('app_build', '112'));
    expect(event.tags, containsPair('runtime_state', 'unavailable'));
    expect(event.contexts['alera_versions'], <String, Object?>{
      'surface': 'desktop',
      'app_version': '0.64.0',
      'app_build': '112',
      'runtime_state': 'unavailable',
    });
  });

  test('adds the live runtime version returned by status.get', () {
    CrashReporting.configureAppVersion(version: '0.64.0', build: '112');
    CrashReporting.updateRuntimeContext(<String, Object?>{
      'runtimeHostVersion': '1.7.0',
      'runtimeHostCommit': 'abc1234',
      'protocolVersion': 4,
    });

    final event = CrashReporting.previewEventForTesting(SentryEvent());

    expect(event!.tags, containsPair('runtime_state', 'connected'));
    expect(event.tags, containsPair('runtime_version', '1.7.0'));
    expect(event.tags, containsPair('runtime_build', 'abc1234'));
    expect(event.tags, containsPair('runtime_protocol', '4'));
    expect(
      event.contexts['alera_versions'],
      containsPair('runtime_version', '1.7.0'),
    );
    expect(
      event.contexts['alera_versions'],
      containsPair('runtime_build', 'abc1234'),
    );
    expect(
      event.contexts['alera_versions'],
      containsPair('runtime_protocol', 4),
    );
  });

  test('drops expected terminal host connection closures', () {
    final event = SentryEvent(
      throwable: const TerminalHostConnectionClosedException(),
    );

    expect(CrashReporting.previewEventForTesting(event), isNull);
  });

  test('keeps terminal host request timeouts as actionable failures', () {
    const timeout = TerminalHostRequestTimeoutException(
      'tab.remove',
      Duration(seconds: 10),
    );
    final event = SentryEvent(throwable: timeout);

    expect(CrashReporting.previewEventForTesting(event), same(event));
    expect(
      timeout.toString(),
      'Terminal host request "tab.remove" timed out after 10000 ms.',
    );
  });

  test('keeps terminal host startup failures', () {
    final event = SentryEvent(
      throwable: TerminalHostStartupException(
        TimeoutException('authentication timed out'),
      ),
    );

    expect(CrashReporting.previewEventForTesting(event), isNotNull);
  });

  test('redacts the message before it leaves the machine', () {
    final event = SentryEvent(
      message: SentryMessage('attach failed with token=abcdef123456'),
    );

    final filtered = CrashReporting.previewEventForTesting(event);

    expect(filtered!.message!.formatted, isNot(contains('abcdef123456')));
    expect(filtered.message!.formatted, contains(kRedactedPlaceholder));
  });

  test('redacts a registered literal inside an exception value', () {
    registerLogSecret('sentry-runtime-token-xyz');
    final event = SentryEvent(
      exceptions: <SentryException>[
        SentryException(
          type: 'StateError',
          value: 'host rejected sentry-runtime-token-xyz',
          throwable: null,
        ),
      ],
    );

    final filtered = CrashReporting.previewEventForTesting(event);

    expect(
      filtered!.exceptions!.single.value,
      isNot(contains('sentry-runtime-token-xyz')),
    );
  });

  test('redacts breadcrumb messages', () {
    final event = SentryEvent(
      breadcrumbs: <Breadcrumb>[
        Breadcrumb(message: 'sent Bearer eyJhbGciOiJIUzI1NiJ9.payload'),
      ],
    );

    final filtered = CrashReporting.previewEventForTesting(event);

    expect(
      filtered!.breadcrumbs!.single.message,
      isNot(contains('eyJhbGciOiJIUzI1NiJ9.payload')),
    );
  });

  test('legacy toggling never enables events', () {
    CrashReporting.setEnabled(true);
    expect(
      CrashReporting.filterEvent(SentryEvent(message: SentryMessage('a'))),
      isNull,
    );

    CrashReporting.setEnabled(false);

    expect(
      CrashReporting.filterEvent(SentryEvent(message: SentryMessage('b'))),
      isNull,
    );
  });

  test('runs the app callback in the caller zone', () async {
    final callerZone = Zone.current;
    late Zone appZone;

    try {
      await CrashReporting.run(
        enabled: true,
        release: 'alera@test',
        appRunner: () => appZone = Zone.current,
      );
    } finally {
      await Sentry.close();
    }

    expect(appZone, same(callerZone));
    expect(CrashReporting.isEnabled, isFalse);
  });
}
