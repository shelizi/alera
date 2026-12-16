import 'package:alera/src/features/language_intelligence/application/language_intelligence_status_port.dart';
import 'package:alera/src/features/language_intelligence/application/mobile_language_approval_port.dart';
import 'package:alera/src/features/language_intelligence/domain/language_intelligence_settings.dart';
import 'package:alera/src/features/language_intelligence/domain/language_intelligence_status.dart';
import 'package:alera/src/features/language_intelligence/domain/language_provider_descriptor.dart';
import 'package:alera/src/features/language_intelligence/infra/builtin_language_extensions.dart';
import 'package:alera/src/features/language_intelligence/presentation/mobile_language_approval_dialog.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/platform/runtime_host/protocol/terminal_host_protocol.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';

const _provider = 'rust.rust-analyzer';
const _path = 'C:/Tools/rust-analyzer.exe';
const _canonical = 'C:/Installed/rust-analyzer.exe';

class _Host implements RuntimeHostClient {
  int revision = 1;
  int reviews = 0;
  int applies = 0;
  bool stale = false;
  bool sessionOnly = false;
  bool storageAvailable = true;
  Map<String, Object?>? approved;
  final calls = <String>[];
  String get revisionId =>
      '00000000-0000-4000-8000-${revision.toString().padLeft(12, '0')}';

  @override
  Stream<RuntimeHostEvent> get runtimeEvents => const Stream.empty();

  Map<String, Object?> snapshot() => {
    'workspaceId': 'ws',
    'instanceId': 'instance',
    'root': 'C:/Projects/demo',
    'revision': revisionId,
    'startupSealed': false,
    'sessionOnly': sessionOnly,
    'storageAvailable': storageAvailable,
    'catalog': [
      {
        'language': 'rust',
        'providers': [
          {'id': _provider, 'program': 'rust-analyzer', 'args': <String>[]},
        ],
      },
    ],
    'servers': {if (approved != null) 'rust': approved},
    'enabledLanguages': [if (approved != null) 'rust'],
  };

  @override
  Future<Object?> runtimeRequest(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]) async {
    calls.add(type);
    switch (type) {
      case 'workspace.listAll':
        return [
          {
            'id': 'ws',
            'name': 'Demo',
            'path': 'C:/Projects/demo',
            'status': 'active',
          },
          {
            'id': 'old',
            'name': 'Archived',
            'path': 'C:/Projects/old',
            'status': 'active',
            'archivedAt': '2026-01-01',
          },
        ];
      case 'languageNavigation.local.snapshot':
        expect(payload, {'workspaceId': 'ws'});
        return snapshot();
      case 'languageNavigation.local.review':
        reviews++;
        expect(payload['expectedRevision'], revisionId);
        expect(payload['confirmed'], isNull);
        final server = payload['server'];
        return {
          ...payload,
          'server': server == null
              ? null
              : {'provider_id': _provider, 'executable': _canonical},
        };
      case 'languageNavigation.local.apply':
        applies++;
        expect(payload['confirmed'], isTrue);
        expect(payload['expectedRevision'], revisionId);
        if (stale) throw StateError('stale revision');
        approved = payload['server'] == null
            ? null
            : Map<String, Object?>.from(payload['server'] as Map);
        revision++;
        return snapshot();
      default:
        throw UnsupportedError(type);
    }
  }
}

class _Status implements LanguageIntelligenceStatusPort {
  int resolves = 0;
  @override
  Future<LanguageIntelligenceProviderStatus> resolve({
    required LanguageProviderDescriptor provider,
    required LanguageActivationSettings settings,
  }) async {
    resolves++;
    expect(provider.id, _provider);
    expect(settings.enabled, isTrue);
    return const LanguageIntelligenceProviderStatus(
      kind: LanguageIntelligenceStatusKind.ready,
      executable: _path,
    );
  }
}

Future<void> _mount(WidgetTester tester, _Host host, _Status status) async {
  tester.view.physicalSize = const Size(1100, 1000);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: MobileLanguageApprovalDialog(
          port: MobileLanguageApprovalPort(host),
          registry: createBuiltinLanguageExtensionRegistry(),
          statusPort: status,
          settings: const EditorSettings(),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

Future<void> _tap(WidgetTester tester, String text) async {
  final target = find.text(text).last;
  await tester.ensureVisible(target);
  await tester.tap(target);
  await tester.pumpAndSettle();
}

void main() {
  testWidgets(
    'resolve existing provider, review canonical command, cancel, approve and revoke',
    (tester) async {
      final host = _Host();
      final status = _Status();
      await _mount(tester, host, status);
      expect(find.text('Not approved for mobile'), findsOneWidget);
      expect(
        find.text(
          'Approval changes persist across Host restarts using the local OS credential store.',
        ),
        findsOneWidget,
      );
      expect(host.applies, 0);
      await _tap(tester, 'Resolve existing desktop server');
      expect(status.resolves, 1);
      await _tap(tester, 'Review and approve');
      expect(find.text(_canonical), findsOneWidget);
      expect(host.applies, 0);
      await _tap(tester, 'Cancel');
      expect(host.applies, 0);
      await _tap(tester, 'Review and approve');
      await _tap(tester, 'Approve');
      expect(host.applies, 1);
      expect(host.approved!['executable'], _canonical);
      expect(find.text('Approved for mobile'), findsOneWidget);
      await _tap(tester, 'Revoke');
      await _tap(tester, 'Revoke');
      expect(host.applies, 2);
      expect(host.approved, isNull);
      expect(find.text('Not approved for mobile'), findsOneWidget);
    },
  );

  testWidgets(
    'unavailable credential storage disables authorization controls',
    (tester) async {
      final host = _Host()..storageAvailable = false;
      await _mount(tester, host, _Status());
      expect(
        find.textContaining('Local credential storage is unavailable'),
        findsOneWidget,
      );
      final button = find.widgetWithText(FilledButton, 'Review and approve');
      expect(tester.widget<FilledButton>(button).onPressed, isNull);
      expect(host.reviews, 0);
      expect(host.applies, 0);
    },
  );

  testWidgets('legacy session-only Host remains supported', (tester) async {
    final host = _Host()..sessionOnly = true;
    await _mount(tester, host, _Status());
    expect(
      find.text('Interactive approval is for the current Host process only.'),
      findsOneWidget,
    );
  });

  testWidgets(
    'failed CAS invalidates the displayed approval rather than silently retrying',
    (tester) async {
      final host = _Host()..stale = true;
      await _mount(tester, host, _Status());
      await _tap(tester, 'Resolve existing desktop server');
      await _tap(tester, 'Review and approve');
      await _tap(tester, 'Approve');
      expect(host.applies, 1);
      expect(find.textContaining('Refresh and review again'), findsOneWidget);
      expect(find.text('Review and approve'), findsNothing);
    },
  );
}
