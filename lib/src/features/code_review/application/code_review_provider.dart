import 'package:alera/src/features/ai_assist/application/ai_assist_providers.dart';
import 'package:alera/src/features/code_review/application/code_review_service.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'code_review_provider.g.dart';

@Riverpod(keepAlive: true)
CodeReviewService codeReviewService(Ref ref) {
  final git = ref.read(gitBackendProvider);
  return CodeReviewService(
    runner: ref.read(agentTaskRunnerProvider),
    loadPatch: (request) => git.readingDiffPatch(
      path: request.workspacePath,
      filePath: request.filePath,
      oldPath: request.oldPath,
      commitOid: request.commitOid,
      parentOid: request.parentOid,
    ),
  );
}
