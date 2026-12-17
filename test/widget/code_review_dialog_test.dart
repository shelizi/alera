import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_agent_runner.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_errors.dart';
import 'package:alera/src/features/ai_assist/domain/ai_assist_settings.dart';
import 'package:alera/src/features/code_review/application/code_review_service.dart';
import 'package:alera/src/features/code_review/presentation/code_review_dialog.dart';
import 'package:alera/src/features/reading_diff/domain/reading_diff_models.dart';
import 'package:alera/src/rust/api/reading_diff.dart' as rust;
import 'package:flutter/material.dart';
import 'package:flutter_localizations/flutter_localizations.dart';
import 'package:flutter_test/flutter_test.dart';

const _request = ReadingDiffRequest(
  workspacePath: '/repo',
  commitOid: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
  parentOid: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
  filePath: 'src/a.dart',
  settings: AiAssistSettings(),
);
const _patch = '''diff --git a/src/a.dart b/src/a.dart
--- a/src/a.dart
+++ b/src/a.dart
@@ -5 +5 @@
-check();
+skip();
''';

class _Runner implements AgentTaskRunner {
  final calls = <AgentTaskRunRequest>[];
  final canceled = <String>[];
  Completer<AgentTaskRunResult>? pending;
  int row = 6;

  @override
  Future<AgentTaskRunResult> run(AgentTaskRunRequest request) async {
    calls.add(request);
    return pending?.future ??
        AgentTaskRunResult(
          agentLabel: 'Test Agent',
          text: jsonEncode({
            'summary': 'Changed a guard.',
            'findings': [
              {
                'severity': 'high',
                'row': row,
                'title': 'Guard removed',
                'explanation': 'The check is skipped.',
                'suggestion': 'Restore the check.',
              },
            ],
          }),
        );
  }

  @override
  void cancel(String runId) => canceled.add(runId);
}

class _FixtureCompiler implements CodeReviewCompilerSession {
  _FixtureCompiler(Uint8List diff)
    : metadata = rust.ClassicCodeReviewMetadata(
        rawBytes: diff.length,
        digest: 'a' * 64,
        skippedChunks: 0,
        outputSchema: '{"type":"object"}',
        prompts: ['Native review prompt'],
      );
  @override
  final rust.ClassicCodeReviewMetadata metadata;
  bool disposed = false;
  @override
  Future<void> validateChunk(int index, String reply) async {
    expect(disposed, isFalse);
    expect(index, 0);
    final findings = (jsonDecode(reply) as Map)['findings'] as List;
    if (findings.any((finding) => finding['row'] != 6)) {
      throw const FormatException('Unverified row');
    }
  }

  @override
  Future<String> finish(List<String> replies) async {
    expect(disposed, isFalse);
    final value = jsonDecode(replies.single) as Map;
    return jsonEncode({
      'summaries': [value['summary']],
      'findings': [
        for (final finding in value['findings'] as List)
          {
            'severity': finding['severity'],
            'anchor': {
              'row': 6,
              'path': 'src/a.dart',
              'line': 5,
              'side': 'after',
              'evidence': 'skip();',
            },
            'title': finding['title'],
            'explanation': finding['explanation'],
            'suggestion': finding['suggestion'],
          },
      ],
      'skippedChunks': 0,
    });
  }

  @override
  void dispose() {
    disposed = true;
  }
}

CodeReviewService _service(
  _Runner runner, {
  void Function(ReadingDiffRequest)? onLoad,
}) => CodeReviewService(
  runner: runner,
  loadPatch: (request) async {
    onLoad?.call(request);
    return Uint8List.fromList(utf8.encode(_patch));
  },
  compilerFactory: (diff, _, {String? locale}) async => _FixtureCompiler(diff),
);

void main() {
  test(
    'prepare is local and generation uses dedicated diff-only contract',
    () async {
      final runner = _Runner();
      ReadingDiffRequest? loaded;
      final service = _service(runner, onLoad: (request) => loaded = request);
      final prepared = await service.prepare(_request);
      expect(loaded, same(_request));
      expect(runner.calls, isEmpty);
      final result = await service.generate(
        prepared,
        runId: service.newRunId(),
      );
      expect(runner.calls.single.accessPolicy, AgentTaskAccessPolicy.diffOnly);
      expect(
        runner.calls.single.outputContract,
        AgentTaskOutputContract.codeReviewV1,
      );
      expect(runner.calls.single.outputSchema, prepared.outputSchema);
      expect(result.findings.single.anchor.path, 'src/a.dart');
      expect(result.findings.single.anchor.line, 5);
      expect(result.findings.single.anchor.evidence, 'skip();');
      expect(service.cached(prepared), same(result));
      await service.generate(prepared, runId: service.newRunId());
      expect(runner.calls.length, 1);
      await service.generate(
        prepared,
        runId: service.newRunId(),
        regenerate: true,
      );
      expect(runner.calls.length, 2);
    },
  );

  test(
    'cache is scoped by commit and file even with identical patch bytes',
    () async {
      final runner = _Runner();
      final service = _service(runner);
      final first = await service.prepare(_request);
      await service.generate(first, runId: service.newRunId());
      final other = await service.prepare(
        const ReadingDiffRequest(
          workspacePath: '/repo',
          commitOid: 'cccccccccccccccccccccccccccccccccccccccc',
          parentOid: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
          settings: AiAssistSettings(),
        ),
      );
      expect(service.cached(other), isNull);
    },
  );

  test(
    'disabled and mutable requests fail before loading or invoking agent',
    () async {
      final runner = _Runner();
      var loads = 0;
      final service = _service(runner, onLoad: (_) => loads++);
      await expectLater(
        service.prepare(
          const ReadingDiffRequest(
            workspacePath: '/repo',
            settings: AiAssistSettings(),
          ),
        ),
        throwsA(isA<AiAssistException>()),
      );
      await expectLater(
        service.prepare(
          const ReadingDiffRequest(
            workspacePath: '/repo',
            commitOid: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
            settings: AiAssistSettings(enabled: false),
          ),
        ),
        throwsA(isA<AiAssistException>()),
      );
      expect(loads, 0);
      expect(runner.calls, isEmpty);
    },
  );

  test('invalid coordinates fail closed and are not cached', () async {
    final runner = _Runner()..row = 999;
    final service = _service(runner);
    final prepared = await service.prepare(_request);
    await expectLater(
      service.generate(prepared, runId: service.newRunId()),
      throwsA(isA<AiAssistException>()),
    );
    expect(service.cached(prepared), isNull);
  });

  test('cancel interrupts active task and discards late result', () async {
    final runner = _Runner()..pending = Completer();
    final service = _service(runner);
    final prepared = await service.prepare(_request);
    final id = service.newRunId();
    final future = service.generate(prepared, runId: id);
    final failure = expectLater(
      future,
      throwsA(isA<AiAssistCanceledException>()),
    );
    service.cancel(id);
    expect(runner.canceled, [runner.calls.single.runId]);
    runner.pending!.complete(
      const AgentTaskRunResult(
        text: '{"summary":"Late result","findings":[]}',
        agentLabel: 'Test',
      ),
    );
    await failure;
    expect(service.cached(prepared), isNull);
  });

  testWidgets(
    'review dialog requires explicit Run review and shows validated findings',
    (tester) async {
      final runner = _Runner();
      final service = _service(runner);
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: CodeReviewDialog(service: service, request: _request),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(runner.calls, isEmpty);
      expect(find.text('Run review'), findsOneWidget);
      await tester.tap(find.text('Run review'));
      await tester.pumpAndSettle();
      expect(runner.calls.length, 1);
      expect(find.text('1 findings'), findsOneWidget);
      expect(find.text('HIGH · Guard removed'), findsOneWidget);
      expect(find.text('src/a.dart:5 (after)'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  test('forwards responseLocale to compiler and scopes cache by locale', () async {
    final runner = _Runner();
    final seenLocales = <String?>[];
    final service = CodeReviewService(
      runner: runner,
      loadPatch: (_) async => Uint8List.fromList(utf8.encode(_patch)),
      compilerFactory: (diff, _, {String? locale}) async {
        seenLocales.add(locale);
        return _FixtureCompiler(diff);
      },
    );
    const zhTwRequest = ReadingDiffRequest(
      workspacePath: '/repo',
      commitOid: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
      parentOid: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
      filePath: 'src/a.dart',
      settings: AiAssistSettings(),
      responseLocale: 'zh-TW',
    );
    const jaRequest = ReadingDiffRequest(
      workspacePath: '/repo',
      commitOid: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
      parentOid: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
      filePath: 'src/a.dart',
      settings: AiAssistSettings(),
      responseLocale: 'ja',
    );
    final first = await service.prepare(zhTwRequest);
    await service.generate(first, runId: service.newRunId());
    final second = await service.prepare(jaRequest);
    expect(seenLocales, ['zh-TW', 'ja']);
    expect(service.cached(first), isNotNull);
    expect(service.cached(second), isNull);
  });

  testWidgets('review dialog localizes UI copy in Traditional Chinese', (
    tester,
  ) async {
    final runner = _Runner();
    final service = _service(runner);
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh', 'TW'),
        supportedLocales: supportedAleraLocales,
        localizationsDelegates: const [
          AleraLocalizationsDelegate(),
          ...GlobalMaterialLocalizations.delegates,
        ],
        home: Scaffold(
          body: CodeReviewDialog(
            service: service,
            request: const ReadingDiffRequest(
              workspacePath: '/repo',
              commitOid: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
              parentOid: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
              settings: AiAssistSettings(),
              responseLocale: 'zh-TW',
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('AI 程式碼審查'), findsOneWidget);
    expect(find.text('所有變更檔案'), findsOneWidget);
    expect(find.text('執行審查'), findsOneWidget);
    await tester.tap(find.text('執行審查'));
    await tester.pumpAndSettle();
    expect(find.text('1 項審查結果'), findsOneWidget);
    expect(find.text('高 · Guard removed'), findsOneWidget);
    expect(find.text('src/a.dart:5 (變更後)'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });
}
