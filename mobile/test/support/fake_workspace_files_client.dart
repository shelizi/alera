import 'dart:async';

import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/domain/prompt_image_upload.dart';
import 'package:alera_mobile/src/features/runtime/domain/runtime_client_surfaces.dart';

/// Every attachment source a prompt can draw from: the two uploads and the
/// workspace-files surface. The runtime client implements them alongside the
/// workspace one, so the fakes do too, because New Workspace and the terminal
/// reach all of them through a single `workspaceClientProvider`.
mixin FakeWorkspaceFilesClient implements MobileCodexWorkspaceClient {
  /// Provided by the host fake, which records every request for assertions.
  List<String> get calls;

  Object? promptImageUploadError;
  int? failPromptImageUploadAt;
  final List<List<int>> promptImageChunks = <List<int>>[];
  int _promptImageUploads = 0;

  // Declared by MobileWorkspaceClient, which the host fake implements; the
  // mixin only carries the behaviour.
  Future<PromptImageUploadResult> uploadPromptImage({
    required String format,
    required int sizeBytes,
    required Stream<List<int>> Function() openRead,
  }) async {
    calls.add('uploadPromptImage $format $sizeBytes');
    if (failPromptImageUploadAt != null) {
      if (failPromptImageUploadAt == _promptImageUploads + 1) {
        throw promptImageUploadError ??
            StateError('prompt image upload failed');
      }
    } else if (promptImageUploadError != null) {
      throw promptImageUploadError!;
    }
    await for (final chunk in openRead()) {
      promptImageChunks.add(List<int>.from(chunk));
    }
    _promptImageUploads += 1;
    return PromptImageUploadResult(
      hostPath: '/runtime/prompt-images/upload-$_promptImageUploads.$format',
    );
  }

  List<String> workspaceFiles = const <String>[];
  bool promptFileUploadSupported = false;
  Object? promptFileUploadError;
  final List<List<int>> promptFileChunks = <List<int>>[];
  final List<MobileWorkspaceQuickOpenSession> stoppedQuickOpenSessions =
      <MobileWorkspaceQuickOpenSession>[];
  int _promptFileUploads = 0;

  @override
  bool get supportsCodexWorkspaceFiles => workspaceFiles.isNotEmpty;

  @override
  bool get supportsWorkspaceDirectoryBrowse => false;
  @override
  bool get supportsWorkspaceDirectoryView => false;
  @override
  bool get supportsWorkspaceImagePreview => false;
  @override
  bool get supportsWorkspaceMediaPreview => false;
  @override
  Future<MobileWorkspaceMediaReceipt> previewWorkspaceMedia({
    required String workspaceId,
    required MobileWorkspaceDirectoryEntry entry,
    required int maxEdge,
  }) async => throw UnsupportedError('Fake host has no media preview.');
  @override
  Future<MobileWorkspaceImageReceipt> previewWorkspaceImage({
    required String workspaceId,
    required MobileWorkspaceDirectoryEntry entry,
    required int maxEdge,
  }) async => throw UnsupportedError('Fake host has no image preview.');

  @override
  bool get supportsWorkspaceTextEdit => false;

  @override
  bool get supportsWorkspaceTextCreate => false;
  @override
  bool get supportsWorkspaceDirectoryCreate => false;

  @override
  Future<String> createWorkspaceDirectory({
    required String workspaceId,
    required String relativeDirectory,
    required String name,
  }) async => throw UnsupportedError('Fake host does not create folders.');

  @override
  bool get supportsWorkspaceTextRename => false;

  @override
  bool get supportsWorkspaceRegularRename => false;

  @override
  bool get supportsWorkspaceRegularMove => false;

  @override
  bool get supportsWorkspaceRegularCopy => false;

  @override
  bool get supportsWorkspaceDirectoryRelocate => false;

  @override
  bool get supportsWorkspaceDirectoryCopy => false;

  @override
  Future<MobileWorkspaceDirectoryRelocationReview>
  selectWorkspaceDirectoryCopy({
    required String workspaceId,
    required String relativePath,
  }) async => throw UnsupportedError('Fake Host does not support folder copy.');

  @override
  Future<MobileWorkspaceDirectoryRelocationReview>
  reviewWorkspaceDirectoryCopy({
    required MobileWorkspaceDirectoryRelocationReview source,
    required String destinationDirectory,
    required String newName,
  }) async => throw UnsupportedError('Fake Host does not support folder copy.');

  @override
  Future<String> copyWorkspaceDirectory(
    MobileWorkspaceDirectoryRelocationReview review,
  ) async => throw UnsupportedError('Fake Host does not support folder copy.');

  @override
  Future<MobileWorkspaceDirectoryRelocationReview>
  selectWorkspaceDirectoryRelocation({
    required String workspaceId,
    required String relativePath,
  }) async =>
      throw UnsupportedError('Fake Host does not support folder relocation.');

  @override
  Future<MobileWorkspaceDirectoryRelocationReview>
  reviewWorkspaceDirectoryRelocation({
    required MobileWorkspaceDirectoryRelocationReview source,
    required String destinationDirectory,
    required String newName,
  }) async =>
      throw UnsupportedError('Fake Host does not support folder relocation.');

  @override
  Future<String> relocateWorkspaceDirectory(
    MobileWorkspaceDirectoryRelocationReview review,
  ) async =>
      throw UnsupportedError('Fake Host does not support folder relocation.');

  @override
  Future<MobileWorkspaceRegularMoveSource> selectWorkspaceRegularCopy({
    required String workspaceId,
    required String relativePath,
  }) async =>
      throw UnsupportedError('Fake host does not support regular copy.');

  @override
  Future<MobileWorkspaceRegularRenameReview> reviewWorkspaceRegularCopy({
    required MobileWorkspaceRegularMoveSource source,
    required String destinationDirectory,
    required String newName,
  }) async =>
      throw UnsupportedError('Fake host does not support regular copy.');

  @override
  Future<String> copyWorkspaceRegularFile(
    MobileWorkspaceRegularRenameReview review,
  ) async => throw UnsupportedError('Fake host does not support regular copy.');

  @override
  Future<MobileWorkspaceRegularMoveSource> selectWorkspaceRegularMove({
    required String workspaceId,
    required String relativePath,
  }) async =>
      throw UnsupportedError('Fake host does not support regular move.');

  @override
  Future<MobileWorkspaceRegularRenameReview> reviewWorkspaceRegularMove({
    required MobileWorkspaceRegularMoveSource source,
    required String destinationDirectory,
  }) async =>
      throw UnsupportedError('Fake host does not support regular move.');

  @override
  Future<String> moveWorkspaceRegularFile(
    MobileWorkspaceRegularRenameReview review,
  ) async => throw UnsupportedError('Fake host does not support regular move.');

  @override
  Future<MobileWorkspaceRegularRenameReview> reviewWorkspaceRegularRename({
    required String workspaceId,
    required String relativePath,
    required String newName,
  }) async =>
      throw UnsupportedError('Fake host does not support regular rename.');

  @override
  Future<String> renameWorkspaceRegularFile(
    MobileWorkspaceRegularRenameReview review,
  ) async =>
      throw UnsupportedError('Fake host does not support regular rename.');

  @override
  bool get supportsWorkspaceTextMove => false;

  @override
  Future<String> moveWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String destinationDirectory,
    required String expectedSha256,
  }) async =>
      throw UnsupportedError('Fake host does not support moving files.');

  @override
  bool get supportsWorkspaceTextTrash => false;
  @override
  bool get supportsWorkspaceNativeTrash => false;
  @override
  bool get supportsWorkspaceCrossVolumeTrash => false;

  @override
  Future<MobileWorkspaceNativeTrashReview> reviewWorkspaceNativeTrash({
    required String workspaceId,
    required String relativePath,
    required bool isDirectory,
  }) async =>
      throw UnsupportedError('Fake Host does not support native recovery.');

  @override
  Future<MobileWorkspaceTrashEntry> moveWorkspaceNativeToTrash(
    MobileWorkspaceNativeTrashReview review, {
    bool allowCrossVolume = false,
  }) async =>
      throw UnsupportedError('Fake Host does not support native recovery.');

  @override
  Future<MobileWorkspaceTrashList> listWorkspaceNativeTrash(
    String workspaceId,
  ) async =>
      throw UnsupportedError('Fake Host does not support native recovery.');

  @override
  Future<String> restoreWorkspaceNativeFromTrash({
    required String workspaceId,
    required MobileWorkspaceTrashEntry item,
    bool allowCrossVolume = false,
  }) async =>
      throw UnsupportedError('Fake Host does not support native recovery.');

  @override
  Future<MobileWorkspaceTrashEntry> moveWorkspaceTextToTrash({
    required String workspaceId,
    required String relativePath,
    required String expectedSha256,
  }) async => throw UnsupportedError('Fake host does not support trash.');

  @override
  Future<MobileWorkspaceTrashList> listWorkspaceTextTrash(
    String workspaceId,
  ) async => throw UnsupportedError('Fake host has no trash records.');

  @override
  Future<String> restoreWorkspaceTextFromTrash({
    required String workspaceId,
    required String trashId,
  }) async => throw UnsupportedError('Fake host does not restore trash.');

  @override
  Future<String> renameWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String newName,
    required String expectedSha256,
  }) async =>
      throw UnsupportedError('Fake runtime does not rename text files.');

  @override
  Future<MobileWorkspaceTextSaveResult> createWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String text,
  }) async =>
      throw UnsupportedError('Fake runtime does not create text files.');

  @override
  Future<MobileWorkspaceTextSaveResult> saveWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String expectedSha256,
    required String text,
  }) async => throw UnsupportedError('Fake host does not support edits.');

  @override
  Future<MobileWorkspaceDirectoryPage> listWorkspaceDirectory({
    required String workspaceId,
    String relativePath = '',
    int offset = 0,
    int limit = 100,
    bool showHidden = false,
    MobileWorkspaceDirectoryView? view,
  }) async => throw UnsupportedError('Fake host has no directory listing.');

  @override
  bool get supportsWorkspaceGitStatus => false;

  @override
  bool get supportsWorkspaceGitStage => false;

  @override
  bool get supportsWorkspaceGitHistory => false;

  @override
  bool get supportsWorkspaceGitCompare => false;

  @override
  Future<MobileWorkspaceGitComparison> compareWorkspaceGitCommits({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
  }) async =>
      throw UnsupportedError('Fake runtime does not compare Git commits.');

  @override
  Future<MobileWorkspaceGitRevisionPatch> loadWorkspaceGitRevisionPatch({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
    required String relativePath,
  }) async =>
      throw UnsupportedError('Fake runtime has no historical Git patches.');

  @override
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitHistory(
    String workspaceId, {
    int limit = 60,
  }) async =>
      throw UnsupportedError('Fake runtime does not support Git history.');

  @override
  Future<void> stageWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    required bool stage,
  }) async =>
      throw UnsupportedError('Fake runtime does not support Git staging.');

  @override
  Future<MobileWorkspaceGitStatus> loadWorkspaceGitStatus(
    String workspaceId, {
    bool initial = false,
  }) async =>
      throw UnsupportedError('Fake runtime does not advertise Git status.');

  @override
  bool get supportsPromptFileUpload => promptFileUploadSupported;

  @override
  bool get supportsPromptAttachmentRead => false;

  @override
  Future<MobileWorkspaceQuickOpenSession> startWorkspaceQuickOpen(
    String workspaceId, {
    String? cwd,
    String? previousSessionId,
  }) async {
    calls.add('startWorkspaceQuickOpen $workspaceId');
    return MobileWorkspaceQuickOpenSession(
      id: 'quick-open-$workspaceId',
      indexedFileCount: workspaceFiles.length,
    );
  }

  @override
  Future<List<MobileWorkspaceQuickOpenMatch>> searchWorkspaceQuickOpen(
    MobileWorkspaceQuickOpenSession session,
    String query, {
    int limit = 20,
  }) async => workspaceFiles
      .where((path) => path.toLowerCase().contains(query.toLowerCase()))
      .take(limit)
      .map(
        (path) => MobileWorkspaceQuickOpenMatch(relativePath: path, score: 1),
      )
      .toList(growable: false);

  @override
  Future<void> stopWorkspaceQuickOpen(
    MobileWorkspaceQuickOpenSession session,
  ) async => stoppedQuickOpenSessions.add(session);

  @override
  Future<MobileWorkspaceFileRange> readWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    String? cwd,
    int offset = 0,
    int length = maxMobileWorkspaceFileRangeBytes,
  }) async => throw UnimplementedError();

  @override
  Future<MobileWorkspaceFileRange> readPromptAttachment({
    required String path,
    int offset = 0,
    int length = maxMobileWorkspaceFileRangeBytes,
  }) async => throw UnimplementedError();

  @override
  Future<PromptFileUploadResult> uploadPromptFile({
    required String name,
    required int sizeBytes,
    required Stream<List<int>> Function() openRead,
  }) async {
    calls.add('uploadPromptFile $name $sizeBytes');
    if (promptFileUploadError != null) {
      throw promptFileUploadError!;
    }
    await for (final chunk in openRead()) {
      promptFileChunks.add(List<int>.from(chunk));
    }
    _promptFileUploads += 1;
    return PromptFileUploadResult(
      hostPath: '/runtime/prompt-files/upload-$_promptFileUploads-$name',
    );
  }
}
