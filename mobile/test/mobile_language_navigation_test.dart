import 'dart:convert';
import 'dart:io';

import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_language_navigation_sheet.dart';
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter_test/flutter_test.dart';

const token = '01234567-89ab-4def-8123-456789abcdef';
final query = MobileLanguageNavigationQuery(
  workspaceId: 'ws',
  requestToken: token,
  relativePath: 'src/main.rs',
  expectedSha256: mobileNavigationDigest('disk'),
  text: '🦀foo\r\n中文\rnext\n',
  caretUtf16: 2,
  kind: MobileLanguageNavigationKind.definition,
);

Map<String, Object?> location({
  String path = 'src/main.rs',
  int line = 0,
  int character = 2,
  String? digest,
}) => {
  'relativePath': path,
  'line': line,
  'character': character,
  'sha256': digest ?? query.sourceSha256,
};

Map<String, Object?> receipt({List<Object?>? locations}) => {
  'workspaceId': 'ws',
  'requestToken': token,
  'sourceSha256': query.sourceSha256,
  'locations': locations ?? [location()],
  'rejected': 0,
  'truncated': false,
};

void main() {
  testWidgets(
    'language results preserve path filtering across locale changes',
    (tester) async {
      final locale = ValueNotifier<Locale>(const Locale('en'));
      addTearDown(locale.dispose);
      final result = MobileLanguageNavigationResult.parse(
        receipt(
          locations: [
            location(),
            location(path: 'lib/Cancel.rs', line: 4),
          ],
        )..['truncated'] = true,
        query,
      );
      final sheet = MobileLanguageNavigationSheet(
        kind: query.kind,
        result: result,
      );
      await tester.pumpWidget(
        ValueListenableBuilder<Locale>(
          valueListenable: locale,
          builder: (_, value, _) => MaterialApp(
            locale: value,
            supportedLocales: mobileSupportedLocales,
            localizationsDelegates: GlobalMaterialLocalizations.delegates,
            home: Scaffold(body: sheet),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), 'Cancel');
      await tester.pumpAndSettle();
      expect(find.text('1 of 2 locations · Partial results'), findsOneWidget);
      locale.value = const Locale('zh', 'TW');
      await tester.pumpAndSettle();
      expect(find.text('共 2 個位置，顯示 1 個 · 部分結果'), findsOneWidget);
      expect(find.text('第 5 行，第 3 欄'), findsOneWidget);
      locale.value = const Locale('ja', 'JP');
      await tester.pumpAndSettle();
      expect(find.text('5 行 3 列'), findsOneWidget);
      expect(find.text('lib/Cancel.rs'), findsOneWidget);
      expect(find.text('src/main.rs'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );
  test(
    'coordinates support UTF-16, CRLF, lone CR, LF and trailing empty lines',
    () {
      final text = query.text;
      expect(mobileNavigationOffset(text, 0, 2), 2);
      expect(mobileNavigationOffset(text, 0, 1), isNull);
      expect(mobileNavigationOffset(text, 0, 5), 5);
      expect(mobileNavigationOffset(text, 0, 6), isNull);
      expect(mobileNavigationOffset(text, 1, 2), 9);
      expect(mobileNavigationOffset(text, 2, 0), 10);
      expect(mobileNavigationOffset(text, 3, 0), text.length);
      expect(mobileNavigationOffset(text, 4, 0), isNull);
      expect(mobileNavigationCaret(text, 6), isFalse);
      expect(mobileNavigationCaret(text, 1), isFalse);
    },
  );

  test(
    'queries contain exact draft data and reject unsafe paths or UTF-16',
    () {
      expect(query.toPayload(), {
        'workspaceId': 'ws',
        'requestToken': token,
        'query': {
          'relativePath': 'src/main.rs',
          'expectedSha256': query.expectedSha256,
          'text': query.text,
          'caretUtf16': 2,
          'kind': 'definition',
        },
      });
      final tokens = List.generate(32, (_) => newMobileNavigationToken());
      expect(tokens.toSet(), hasLength(32));
      expect(tokens.every(mobileNavigationToken), isTrue);
      for (final path in [
        '../a.rs',
        '/a.rs',
        'C:/a.rs',
        'x\\a.rs',
        '.git/a.rs',
        'NUL.rs',
        'a.rs:stream',
      ]) {
        expect(mobileNavigationPath(path), isFalse, reason: path);
      }
      expect(mobileNavigationLanguage('src/A.TSX'), 'typescript');
      expect(mobileNavigationLanguage('README.md'), isNull);
      for (final text in [
        String.fromCharCode(0xd800),
        'a\u0000b',
        '中' * (maxMobileLanguageDocumentBytes ~/ 2),
      ]) {
        final bad = MobileLanguageNavigationQuery(
          workspaceId: 'ws',
          requestToken: token,
          relativePath: 'src/main.rs',
          expectedSha256: query.expectedSha256,
          text: text,
          caretUtf16: 0,
          kind: MobileLanguageNavigationKind.references,
        );
        expect(bad.toPayload, throwsFormatException);
      }
    },
  );

  test(
    'response binds workspace, token, source hash, coordinates and limits',
    () {
      final result = MobileLanguageNavigationResult.parse(receipt(), query);
      expect(result.locations.single.offsetIn(query.text), 2);
      expect(result.locations.single.offsetIn('changed'), isNull);
      expect(result.incomplete, isFalse);
      for (final key in ['workspaceId', 'requestToken', 'sourceSha256']) {
        expect(
          () => MobileLanguageNavigationResult.parse(
            receipt()..[key] = 'wrong',
            query,
          ),
          throwsFormatException,
        );
      }
      for (final bad in [
        location(path: '../outside.rs'),
        location(character: 1),
        location(line: 99),
        location(digest: mobileNavigationDigest('old')),
      ]) {
        expect(
          () => MobileLanguageNavigationResult.parse(
            receipt(locations: [bad]),
            query,
          ),
          throwsFormatException,
        );
      }
      expect(
        MobileLanguageNavigationResult.parse(
          receipt()
            ..['rejected'] = 2
            ..['truncated'] = true,
          query,
        ).incomplete,
        isTrue,
      );
      expect(
        () => MobileLanguageNavigationResult.parse(
          receipt(locations: List.filled(201, location())),
          query,
        ),
        throwsFormatException,
      );
      expect(
        () => parseMobileLanguageStatus({
          'workspaceId': 'ws',
          'enabledLanguages': ['rust', 'rust'],
        }, 'ws'),
        throwsFormatException,
      );
      expect(
        () => parseMobileLanguageStatus({
          'workspaceId': 'other',
          'enabledLanguages': ['rust'],
        }, 'ws'),
        throwsFormatException,
      );
    },
  );

  test(
    'WebSocket client negotiates capability and sends status/navigation/cancel',
    () async {
      final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
      final sockets = <WebSocket>[];
      final clients = <MobileRuntimeClient>[];
      final calls = <(String, Map<String, Object?>)>[];
      var supported = true;
      var wrong = false;
      var closing = false;
      server.listen((request) async {
        final socket = await WebSocketTransformer.upgrade(request);
        sockets.add(socket);
        socket.listen((raw) {
          if (closing) return;
          final message = jsonDecode(raw as String) as Map<String, Object?>;
          final type = message['type'] as String;
          final payload = (message['payload'] as Map? ?? {})
              .cast<String, Object?>();
          calls.add((type, payload));
          final response = switch (type) {
            'mobile.hello' => {
              'runtimeCapabilities': [
                if (supported) mobileWorkspaceLanguageNavigationCapability,
              ],
            },
            'mobile.workspaceLanguage.status' => {
              'workspaceId': 'ws',
              'enabledLanguages': ['rust'],
            },
            'mobile.workspaceLanguage.navigate' =>
              (receipt()..['requestToken'] = wrong ? 'wrong' : token),
            'mobile.workspaceLanguage.cancel' => {'canceled': true},
            _ => <String, Object?>{},
          };
          if (message['id'] != null && socket.readyState == WebSocket.open) {
            socket.add(
              jsonEncode({
                'id': message['id'],
                'ok': true,
                'payload': response,
              }),
            );
          }
        });
      });
      addTearDown(() async {
        closing = true;
        for (final client in clients) {
          await client.dispose();
        }
        for (final socket in sockets) {
          await socket.close();
        }
        await server.close(force: true);
      });
      Future<MobileRuntimeClient> connect() async {
        final client = await MobileRuntimeClient.connect(
          'ws://${server.address.address}:${server.port}',
        );
        clients.add(client);
        await client.authenticate(deviceId: 'phone', deviceToken: 'token');
        return client;
      }

      final client = await connect();
      expect(client.supportsLanguageNavigation, isTrue);
      expect(await client.loadLanguageNavigationStatus('ws'), {'rust'});
      expect(
        (await client.navigateWorkspaceLanguage(query)).locations.single
            .offsetIn(query.text),
        2,
      );
      expect(await client.cancelWorkspaceLanguage(token), isTrue);
      expect(
        calls
            .singleWhere(
              (call) => call.$1 == 'mobile.workspaceLanguage.navigate',
            )
            .$2,
        query.toPayload(),
      );
      wrong = true;
      await expectLater(
        client.navigateWorkspaceLanguage(query),
        throwsFormatException,
      );
      supported = false;
      final legacy = await connect();
      expect(legacy.supportsLanguageNavigation, isFalse);
      final count = calls
          .where((call) => call.$1.startsWith('mobile.workspaceLanguage.'))
          .length;
      await expectLater(
        legacy.navigateWorkspaceLanguage(query),
        throwsUnsupportedError,
      );
      expect(
        calls
            .where((call) => call.$1.startsWith('mobile.workspaceLanguage.'))
            .length,
        count,
      );
    },
  );
}
