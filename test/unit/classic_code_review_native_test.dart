import 'dart:convert';
import 'dart:io';

import 'package:alera/src/features/ai_assist/application/ai_assist_agent_runner.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_errors.dart';
import 'package:alera/src/features/ai_assist/domain/ai_assist_settings.dart';
import 'package:alera/src/features/code_review/application/code_review_service.dart';
import 'package:alera/src/features/code_review/domain/code_review_models.dart';
import 'package:alera/src/features/reading_diff/domain/reading_diff_models.dart';
import 'package:alera/src/rust/api/reading_diff.dart' as rust;
import 'package:alera/src/rust/frb_generated.dart';
import 'package:alera/src/shared/infra/process/rust_process_runner.dart';
import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:flutter_test/flutter_test.dart';

const _patch = '''diff --git a/src/main.rs b/src/main.rs
--- a/src/main.rs
+++ b/src/main.rs
@@ -5 +5 @@
-check();
+skip();
''';

String _reply(int row) => jsonEncode({
  'summary': 'Guard changed.',
  'findings': [
    {
      'severity': 'high',
      'row': row,
      'title': 'Guard removed',
      'explanation': 'The check no longer runs.',
      'suggestion': 'Restore the check.',
    },
  ],
});

class _Runner implements AgentTaskRunner {
  int row = 6;
  final calls = <AgentTaskRunRequest>[];

  @override
  Future<AgentTaskRunResult> run(AgentTaskRunRequest request) async {
    calls.add(request);
    return AgentTaskRunResult(text: _reply(row), agentLabel: 'Fixture Agent');
  }

  @override
  void cancel(String runId) {}
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final dll = Platform.environment['ALERA_NATIVE_GIT_TEST_DLL'];
  final liveAgent = Platform.environment['ALERA_LIVE_CODE_REVIEW_AGENT'];
  test(
    'live Claude reviews only an isolated synthetic committed patch',
    () async {
      final root = await Directory.systemTemp.createTemp(
        'alera-review-fixture-',
      );
      try {
        const patch = '''diff --git a/fixture.rs b/fixture.rs
--- a/fixture.rs
+++ b/fixture.rs
@@ -1,3 +1,3 @@
 fn withdraw(balance: i64, amount: i64) -> i64 {
-    balance - amount
+    balance + amount
 }
''';
        final service = CodeReviewService(
          runner: CliAgentTaskRunner(processRunner: const RustProcessRunner()),
          loadPatch: (_) async => Uint8List.fromList(utf8.encode(patch)),
        );
        final preparation = await service.prepare(
          ReadingDiffRequest(
            workspacePath: root.path,
            commitOid: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
            parentOid: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
            settings: const AiAssistSettings(
              agent: 'claude',
              timeoutSeconds: 60,
            ),
          ),
        );
        try {
          final result = await service.generate(
            preparation,
            runId: service.newRunId(),
          );
          expect(result.summaries, isNotEmpty);
          expect(result.findings, isNotEmpty);
          expect(
            result.findings.every(
              (finding) =>
                  finding.anchor.path == 'fixture.rs' &&
                  finding.anchor.line == 2,
            ),
            isTrue,
          );
        } finally {
          preparation.dispose();
        }
      } finally {
        await root.delete(recursive: true);
      }
    },
    skip: dll == null || liveAgent != 'claude'
        ? 'Opt-in live provider; synthetic fixture only.'
        : false,
    timeout: const Timeout(Duration(seconds: 100)),
  );
  setUpAll(() async {
    if (dll != null) {
      expect(File(dll).existsSync(), isTrue);
      await RustLib.init(externalLibrary: ExternalLibrary.open(dll));
    }
  });

  test(
    'native snapshot uses exact source and rejects invalid model rows',
    () async {
      final bytes = Uint8List.fromList(utf8.encode(_patch));
      final session = await rust.prepareClassicCodeReview(
        diff: bytes,
        promptLimit: 65536,
      );
      try {
        final metadata = await session.metadata();
        expect(metadata.rawBytes, bytes.length);
        expect(metadata.digest.length, 64);
        expect(metadata.prompts, hasLength(1));
        expect(metadata.prompts.single, contains('skip();'));
        bytes.fillRange(0, bytes.length, 0);
        await session.validateChunk(index: 0, reply: _reply(6));
        for (final row in [1, 4, 999]) {
          await expectLater(
            session.validateChunk(index: 0, reply: _reply(row)),
            throwsA(isA<rust.ReadingDiffError>()),
          );
        }
        await expectLater(
          session.validateChunk(index: 1, reply: _reply(6)),
          throwsA(isA<rust.ReadingDiffError>()),
        );
        await expectLater(
          session.finish(replies: []),
          throwsA(isA<rust.ReadingDiffError>()),
        );
        final receipt = await session.finish(replies: [_reply(6)]);
        final result = CodeReviewResult.fromNativeReceipt(
          receipt,
          agentLabel: 'Fixture',
          model: 'test',
          expectedChunks: 1,
          skippedChunks: 0,
        );
        final finding = result.findings.single;
        expect(finding.anchor.path, 'src/main.rs');
        expect(finding.anchor.line, 5);
        expect(finding.anchor.side, CodeReviewSide.after);
        expect(finding.anchor.evidence, 'skip();');
      } finally {
        session.dispose();
      }
    },
    skip: dll == null ? 'Requires the rebuilt native library.' : false,
  );

  test(
    'Classic service uses actual shared Rust compiler and diff-only runner',
    () async {
      final runner = _Runner();
      final service = CodeReviewService(
        runner: runner,
        loadPatch: (_) async => Uint8List.fromList(utf8.encode(_patch)),
      );
      final preparation = await service.prepare(
        const ReadingDiffRequest(
          workspacePath: '/fixture',
          commitOid: 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
          parentOid: 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb',
          settings: AiAssistSettings(),
        ),
      );
      try {
        expect(runner.calls, isEmpty);
        final result = await service.generate(
          preparation,
          runId: service.newRunId(),
        );
        expect(result.findings.single.anchor.evidence, 'skip();');
        expect(
          runner.calls.single.accessPolicy,
          AgentTaskAccessPolicy.diffOnly,
        );
        expect(
          runner.calls.single.outputContract,
          AgentTaskOutputContract.codeReviewV1,
        );
        runner.row = 999;
        await expectLater(
          service.generate(
            preparation,
            runId: service.newRunId(),
            regenerate: true,
          ),
          throwsA(isA<AiAssistException>()),
        );
        expect(service.cached(preparation), same(result));
      } finally {
        preparation.dispose();
      }
    },
    skip: dll == null ? 'Requires the rebuilt native library.' : false,
  );
}
