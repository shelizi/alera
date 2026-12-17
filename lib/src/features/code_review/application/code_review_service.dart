import 'dart:convert';
import 'dart:typed_data';

import 'package:alera/src/features/agent_status/domain/agent_status.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_agent_runner.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_diff_only_execution.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_errors.dart';
import 'package:alera/src/features/ai_assist/application/ai_assist_registry.dart';
import 'package:alera/src/features/code_review/domain/code_review_models.dart';
import 'package:alera/src/features/reading_diff/application/reading_diff_service.dart';
import 'package:alera/src/features/reading_diff/domain/reading_diff_models.dart';
import 'package:alera/src/rust/api/reading_diff.dart' as rust;
import 'package:alera/src/shared/infra/git/git_exception.dart';

typedef CodeReviewPatchLoader = Future<Uint8List> Function(
  ReadingDiffRequest request,
);
typedef CodeReviewCompilerFactory = Future<CodeReviewCompilerSession> Function(
  Uint8List diff,
  int promptLimit, {
  String? locale,
});

/// Narrow injectable port. Production owns a Rust immutable review snapshot.
/// Test doubles exercise orchestration; native contract tests exercise the
/// actual source validation.
abstract interface class CodeReviewCompilerSession {
  rust.ClassicCodeReviewMetadata get metadata;
  Future<void> validateChunk(int index, String reply);
  Future<String> finish(List<String> replies);
  void dispose();
}

final class _NativeCompilerSession implements CodeReviewCompilerSession {
  _NativeCompilerSession(this._session, this.metadata);
  final rust.ClassicCodeReviewSession _session;
  @override
  final rust.ClassicCodeReviewMetadata metadata;

  static Future<CodeReviewCompilerSession> open(
    Uint8List diff,
    int promptLimit, {
    String? locale,
  }) async {
    final session = await rust.prepareClassicCodeReview(
      diff: diff,
      promptLimit: promptLimit,
      locale: locale,
    );
    try {
      return _NativeCompilerSession(session, await session.metadata());
    } catch (_) {
      session.dispose();
      rethrow;
    }
  }

  @override
  Future<void> validateChunk(int index, String reply) =>
      _session.validateChunk(index: index, reply: reply);
  @override
  Future<String> finish(List<String> replies) =>
      _session.finish(replies: replies);
  @override
  void dispose() => _session.dispose();
}

final class CodeReviewPreparation {
  CodeReviewPreparation._({
    required this.request,
    required this.agentType,
    required this.model,
    required this.effort,
    required CodeReviewCompilerSession compiler,
  }) : _compiler = compiler,
       rawBytes = compiler.metadata.rawBytes,
       digest = compiler.metadata.digest,
       outputSchema = compiler.metadata.outputSchema,
       chunks = List.unmodifiable(compiler.metadata.prompts),
       skippedChunks = compiler.metadata.skippedChunks;

  final ReadingDiffRequest request;
  final AgentType agentType;
  final String model;
  final String? effort;
  final int rawBytes;
  final String digest;
  final String outputSchema;
  final List<String> chunks;
  final int skippedChunks;
  final CodeReviewCompilerSession _compiler;
  bool _running = false;
  bool _retired = false;
  bool _disposed = false;

  void _acquire() {
    if (_retired || _running) {
      throw const AiAssistException(
        'Code Review preparation is no longer available or is running.',
      );
    }
    _running = true;
  }

  void _release() {
    _running = false;
    _disposeIfIdle();
  }

  void dispose() {
    _retired = true;
    _disposeIfIdle();
  }

  void _disposeIfIdle() {
    if (_retired && !_running && !_disposed) {
      _disposed = true;
      _compiler.dispose();
    }
  }
}

/// Review never modifies Git, reads working-tree drafts, or trusts model
/// source coordinates. Its only source is the pinned committed diff.
final class CodeReviewService {
  CodeReviewService({
    required this._loadPatch,
    required this._runner,
    CodeReviewCompilerFactory? compilerFactory,
  }) : _compilerFactory = compilerFactory ?? _NativeCompilerSession.open;

  final CodeReviewPatchLoader _loadPatch;
  final AgentTaskRunner _runner;
  final CodeReviewCompilerFactory _compilerFactory;
  final _activeRuns = <String, String?>{};
  final _canceled = <String>{};
  final _cache = <String, CodeReviewResult>{};
  int _nextRun = 0;

  Future<CodeReviewPreparation> prepare(ReadingDiffRequest request) async {
    if (!request.settings.enabled) {
      throw const AiAssistException('AI Assist is disabled.');
    }
    final oid = RegExp(r'^[0-9a-fA-F]{40}$');
    if (!oid.hasMatch(request.commitOid ?? '') ||
        (request.parentOid != null && !oid.hasMatch(request.parentOid!)) ||
        request.commitOid == request.parentOid ||
        request.area != null ||
        request.baseRef != null) {
      throw const AiAssistException(
        'Code Review requires a pinned commit comparison.',
      );
    }
    final agent = readingDiffAgentTypeForSettings(request.settings);
    requireDiffOnlyAiAssistAgentType(agent);
    final spec = aiAssistCapabilityFor(agent);
    if (spec == null) {
      throw const AiAssistException('No supported Code Review agent.');
    }
    final model = modelForAgentType(
      agent,
      readingDiffModelForSettingsType(request.settings, agent) ??
          defaultModelIdForAgentType(agent, request.settings),
      extraModels: discoveredModelsForAgentType(request.settings, agent),
    );
    final effort = effectiveReadingDiffEffort(
      request.settings,
      .readingDiff,
      model,
    );
    final Uint8List raw;
    try {
      raw = await _loadPatch(request);
    } on GitException catch (error) {
      throw AiAssistException(error.context);
    }
    if (raw.isEmpty || raw.length > 4 * 1024 * 1024) {
      throw const AiAssistException(
        'No complete committed diff within the 4 MiB review limit. Select individual files.',
      );
    }
    CodeReviewCompilerSession? compiler;
    try {
      compiler = await _compilerFactory(
        Uint8List.fromList(raw),
        spec.maxPromptBytes.clamp(16384, 1024 * 1024),
        locale: request.responseLocale,
      );
      final meta = compiler.metadata;
      if (meta.rawBytes != raw.length ||
          meta.prompts.isEmpty ||
          meta.prompts.length + meta.skippedChunks > 64 ||
          meta.outputSchema.isEmpty ||
          meta.digest.length != 64) {
        throw const AiAssistException(
          'Invalid native Code Review preparation.',
        );
      }
      return CodeReviewPreparation._(
        request: request,
        agentType: agent,
        model: model.id,
        effort: effort,
        compiler: compiler,
      );
    } on rust.ReadingDiffError catch (error) {
      compiler?.dispose();
      throw AiAssistException(error.message);
    } catch (_) {
      compiler?.dispose();
      rethrow;
    }
  }

  String _cacheKey(CodeReviewPreparation preparation) => jsonEncode([
    'code-review-rust-v1',
    preparation.request.workspacePath,
    preparation.request.commitOid,
    preparation.request.parentOid,
    preparation.request.filePath,
    preparation.request.oldPath,
    preparation.digest,
    preparation.outputSchema,
    preparation.agentType.name,
    preparation.model,
    preparation.effort,
    preparation.request.responseLocale,
  ]);

  CodeReviewResult? cached(CodeReviewPreparation preparation) {
    final key = _cacheKey(preparation);
    final result = _cache.remove(key);
    if (result != null) _cache[key] = result;
    return result;
  }

  String newRunId() =>
      'code-review-${DateTime.now().microsecondsSinceEpoch}-${_nextRun++}';

  Future<CodeReviewResult> generate(
    CodeReviewPreparation preparation, {
    required String runId,
    bool regenerate = false,
    void Function(int completed, int total)? onProgress,
  }) async {
    if (_activeRuns.containsKey(runId)) {
      throw const AiAssistException('Code Review is already running.');
    }
    preparation._acquire();
    _activeRuns[runId] = null;
    _canceled.remove(runId);
    final replies = <String>[];
    var replyBytes = 0;
    var agentLabel = agentDisplayName(preparation.agentType);
    final total = preparation.chunks.length;
    try {
      if (!regenerate) {
        final result = cached(preparation);
        if (result != null) {
          onProgress?.call(total, total);
          return result;
        }
      }
      for (final prompt in preparation.chunks) {
        _checkCanceled(runId);
        onProgress?.call(replies.length, total);
        final taskId = '$runId:${replies.length}';
        _activeRuns[runId] = taskId;
        final response = await _runner.run(
          AgentTaskRunRequest(
            settings: preparation.request.settings,
            prompt: prompt,
            runId: taskId,
            workingDirectory: preparation.request.workspacePath,
            agentType: preparation.agentType,
            model: preparation.model,
            reasoning: preparation.effort,
            accessPolicy: .diffOnly,
            outputContract: .codeReviewV1,
            outputSchema: preparation.outputSchema,
          ),
        );
        _activeRuns[runId] = null;
        _checkCanceled(runId);
        replyBytes += utf8.encode(response.text).length;
        if (replyBytes > 512 * 1024) {
          throw const AiAssistException(
            'Code Review replies exceed the total output budget.',
          );
        }
        await preparation._compiler.validateChunk(
          replies.length,
          response.text,
        );
        _checkCanceled(runId);
        replies.add(response.text);
        agentLabel = response.agentLabel;
      }
      final receipt = await preparation._compiler.finish(replies);
      _checkCanceled(runId);
      final result = CodeReviewResult.fromNativeReceipt(
        receipt,
        agentLabel: agentLabel,
        model: preparation.model,
        expectedChunks: total,
        skippedChunks: preparation.skippedChunks,
      );
      final key = _cacheKey(preparation);
      _cache.remove(key);
      _cache[key] = result;
      while (_cache.length > 8) {
        _cache.remove(_cache.keys.first);
      }
      onProgress?.call(total, total);
      return result;
    } on rust.ReadingDiffError catch (error) {
      throw AiAssistException(error.message);
    } on FormatException {
      throw const AiAssistException('The review receipt is invalid.');
    } finally {
      _activeRuns.remove(runId);
      _canceled.remove(runId);
      preparation._release();
    }
  }

  void cancel(String runId) {
    if (!_activeRuns.containsKey(runId)) return;
    _canceled.add(runId);
    final taskId = _activeRuns[runId];
    if (taskId != null) _runner.cancel(taskId);
  }

  void _checkCanceled(String runId) {
    if (_canceled.contains(runId)) throw const AiAssistCanceledException();
  }
}
