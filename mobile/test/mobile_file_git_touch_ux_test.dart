import 'dart:async';
import 'dart:convert';
import 'dart:ui' as ui;

import 'package:alera_mobile/src/app/app_navigation.dart';
import 'package:alera_mobile/src/app/edge_back_navigation.dart';
import 'package:alera_mobile/src/app/horizontal_page_transition.dart';
import 'package:alera_mobile/src/app/theme/alera_theme.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_viewer_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_media_preview_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_text_create_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_trash_screen.dart';
import 'package:crypto/crypto.dart' as crypto;
import 'package:flutter/services.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/workbench_providers.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_content_search_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_directory_browser_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_git_status_screen.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:alera_mobile/src/features/workbench/infra/local_workspace_directory_places_repository.dart';

import 'support/fake_terminal_client.dart';

class _Host implements MobileRuntimeClient {
  @override
  bool get supportsWorkspaceUpload => false;
  @override
  bool get supportsWorkspaceZip => false;
  @override
  bool get supportsWorkspaceZipCreate => false;
  @override
  bool get supportsWorkspaceEntryDetails => false;
  @override
  bool get supportsDesktopNavigation => false;
  @override
  bool get supportsNestedGitScope => false;
  @override
  bool get supportsWorkspaceDirectoryBrowse => true;
  @override
  bool get supportsWorkspaceFilenameCursor => false;

  final directories = <(String, bool)>[];
  final directoryViews = <(int, MobileWorkspaceDirectoryView?)>[];
  bool directoryViewSupported = false;
  @override
  bool get supportsWorkspaceDirectoryView => directoryViewSupported;
  bool imagePreviewSupported = false;
  final hostImagePreviews = <(String, int)>[];
  MobileWorkspaceImageReceipt? hostImageReceipt;
  @override
  Future<MobileWorkspaceImageReceipt> previewWorkspaceImage({required String workspaceId, required MobileWorkspaceDirectoryEntry entry, required int maxEdge}) async {
    if (!imagePreviewSupported || workspaceId != 'workspace') throw StateError('Preview unavailable');
    hostImagePreviews.add((entry.relativePath, maxEdge));
    return hostImageReceipt!;
  }
  @override
  bool get supportsWorkspaceImagePreview => imagePreviewSupported;
  bool mediaPreviewSupported = false;
  final mediaPreviews = <(String, int)>[];
  MobileWorkspaceMediaReceipt? mediaReceipt;
  @override
  bool get supportsWorkspaceMediaPreview => mediaPreviewSupported;
  @override
  Future<MobileWorkspaceMediaReceipt> previewWorkspaceMedia({
    required String workspaceId,
    required MobileWorkspaceDirectoryEntry entry,
    required int maxEdge,
  }) async {
    if (!mediaPreviewSupported || workspaceId != 'workspace') throw StateError('Media preview unavailable');
    mediaPreviews.add((entry.relativePath, maxEdge));
    return mediaReceipt!;
  }
  final areas = <(String, MobileGitDiffArea, bool)>[];
  final stages = <(String, bool)>[];
  bool scoped = true;
  bool textMutations = true;
  bool binaryFile = false;
  bool wrongReadPath = false;
  final renames = <(String, String, String)>[];
  final fileReads = <String>[];
  final imageBytes = <String, Uint8List>{};
  final imageReadRanges = <(String, int, int)>[];
  static const content = 'needle\nneedle again\n';
  String fileContent = content;
  bool createEnabled = true;
  bool wrongCopyReceipt = false;
  final copies = <String, String>{};
  int copyRequests = 0;
  final moves = <(String, String, String)>[];
  bool sourceMoved = false;
  bool wrongMoveReceipt = false;
  bool batchSupported = true;
  bool batchFailed = false;
  Completer<void>? batchGate;
  final batches = <(List<String>, bool)>[];
  List<MobileWorkspaceGitStatusEntry>? customChanges;
  bool wrongArea = false;
  int combinedReads = 0;
  bool fileHistory = false;
  bool staleFileHistory = false;
  final historyReads = <(String, int?)>[];
  final historyPatches = <(String, String?, String)>[];
  bool wrongHistoryPatch = false;
  @override
  bool get supportsWorkspaceGitFileHistory => fileHistory;
  bool fileCompare = false;
  bool wrongFileCompare = false;
  bool staleFileCompare = false;
  final fileCompareCatalogReads = <String>[];
  final fileCompareReads = <(String, String, bool, String, bool)>[];
  @override
  Future<MobileGitFileCompareCatalog> loadWorkspaceGitFileCompareBranches(
    String workspaceId, {
    required String relativePath,
  }) async {
    expect(workspaceId, 'workspace');
    fileCompareCatalogReads.add(relativePath);
    return MobileGitFileCompareCatalog(
      workspaceId: workspaceId,
      instanceId: 'instance',
      relativePath: relativePath,
      currentBranch: 'main',
      branches: [
        MobileGitFileCompareBranch(
          name: 'main',
          remote: false,
          commitId: 'a' * 40,
        ),
        MobileGitFileCompareBranch(
          name: 'origin/topic',
          remote: false,
          commitId: 'b' * 40,
        ),
        MobileGitFileCompareBranch(
          name: 'origin/topic',
          remote: true,
          commitId: 'c' * 40,
        ),
      ],
    );
  }

  @override
  Future<MobileGitFileComparison> compareWorkspaceGitFile(
    MobileGitFileCompareCatalog catalog,
    MobileGitFileCompareBranch branch, {
    bool fullContext = false,
  }) async {
    fileCompareReads.add((
      catalog.relativePath,
      branch.name,
      branch.remote,
      branch.commitId,
      fullContext,
    ));
    if (staleFileCompare) throw StateError('Branch changed');
    return MobileGitFileComparison(
      catalog: catalog,
      branch: wrongFileCompare ? catalog.branches.first : branch,
      status: MobileGitFileCompareStatus.modified,
      patch: '@@ -1 +1 @@\n-branch\n+saved file\n',
      truncated: false,
      fullContext: fullContext,
      branchBytes: 7,
      worktreeBytes: 11,
      worktreeSha256: 'd' * 64,
    );
  }

  @override
  bool get supportsWorkspaceGitFileCompare => fileCompare;
  bool fileLatest = false;
  bool changedLatest = false;
  final latestReads = <(String, bool, String?)>[];
  @override
  bool get supportsWorkspaceGitFileLatest => fileLatest;
  @override
  Future<MobileGitFileLatestComparison> compareWorkspaceGitFileLatest(
    String workspaceId, {
    required String relativePath,
    bool fullContext = false,
    MobileGitFileLatestComparison? expected,
  }) async {
    expect(workspaceId, 'workspace');
    latestReads.add((relativePath, fullContext, expected?.headOid));
    return MobileGitFileLatestComparison(
      workspaceId: workspaceId,
      instanceId: 'instance',
      relativePath: relativePath,
      headOid: changedLatest ? 'c' * 40 : 'a' * 40,
      revisionOid: changedLatest ? 'd' * 40 : 'b' * 40,
      revisionSubject: changedLatest
          ? 'Updated revision'
          : 'Latest file change',
      diff: MobileGitFileDiffContent(
        status: MobileGitFileCompareStatus.modified,
        patch: '@@ -1 +1 @@\n-old\n+working\n',
        truncated: false,
        fullContext: fullContext,
        branchBytes: 4,
        worktreeBytes: 8,
        worktreeSha256: 'e' * 64,
      ),
    );
  }

  bool gitBlame = false;
  bool staleBlame = false;
  bool wrongBlameCommit = false;
  final blameReads = <(String, MobileGitBlameVersion, int?)>[];
  final blameDetails = <(String, int)>[];

  @override
  Future<MobileGitBlamePage> loadWorkspaceGitBlame(
    String workspaceId, {
    required String relativePath,
    required MobileGitBlameVersion version,
    MobileGitBlameCursor? cursor,
  }) async {
    expect(workspaceId, 'workspace');
    blameReads.add((relativePath, version, cursor?.offset));
    final committed = MobileGitBlameLine(
      line: 1,
      text: 'fn main() {',
      textTruncated: false,
      commitId: 'a' * 40,
      author: 'Alice',
      summary: 'Create file',
      timestamp: 1700000000,
      originPath: relativePath,
      originLine: 1,
    );
    return MobileGitBlamePage(
      workspaceId: workspaceId,
      instanceId: 'instance',
      relativePath: relativePath,
      version: version,
      headOid: 'a' * 40,
      snapshotSha256: cursor != null && staleBlame ? 'c' * 64 : 'b' * 64,
      totalLines: 3,
      lines: cursor == null
          ? [
              committed,
              if (version == MobileGitBlameVersion.saved)
                const MobileGitBlameLine(
                  line: 2,
                  text: 'working edit',
                  textTruncated: false,
                )
              else
                MobileGitBlameLine(
                  line: 2,
                  text: 'committed line',
                  textTruncated: false,
                  commitId: 'a' * 40,
                  author: 'Alice',
                  summary: 'Create file',
                  timestamp: 1700000000,
                  originPath: relativePath,
                  originLine: 2,
                ),
            ]
          : [
              MobileGitBlameLine(
                line: 3,
                text: '}',
                textTruncated: false,
                commitId: 'a' * 40,
                author: 'Alice',
                summary: 'Create file',
                timestamp: 1700000000,
                originPath: relativePath,
                originLine: 3,
              ),
            ],
      nextCursor: cursor == null
          ? MobileGitBlameCursor(offset: 2, fingerprint: 'e' * 64)
          : null,
    );
  }

  @override
  Future<MobileGitFileHistoryEntry> loadWorkspaceGitBlameCommit(
    MobileGitBlamePage page,
    MobileGitBlameLine line,
  ) async {
    blameDetails.add((page.relativePath, line.line));
    return MobileGitFileHistoryEntry(
      MobileWorkspaceGitCommit(
        id: wrongBlameCommit ? 'b' * 40 : line.commitId!,
        summary: 'Create file',
        message: 'Create file',
        author: 'Alice',
        timestamp: 1700000000,
        parents: [],
      ),
      [null],
    );
  }

  @override
  bool get supportsWorkspaceGitBlame => gitBlame;
  @override
  bool get supportsWorkspaceContentSearch => true;
  @override
  bool get supportsWorkspaceTextCreate => createEnabled;
  @override
  bool get supportsWorkspaceDirectoryCreate => false;
  @override
  bool get supportsWorkspaceTextTrash => textMutations;

  List<MobileWorkspaceDirectoryEntry>? batchEntries;
  final unavailableDirectoryPaths = <String>{};
  bool nativeRecoverySupported = false;
  bool crossVolumeRecoverySupported = false;
  final crossVolumeTrashConsents = <bool>[];
  final crossVolumeRestoreConsents = <bool>[];
  bool rejectNativeReview = false;
  bool wrongNativeReceipt = false;
  bool rejectNativeRestore = false;
  final nativeReviews = <(String, bool)>[];
  final nativeMoves = <MobileWorkspaceNativeTrashReview>[];
  final nativeRestores = <String>[];
  final nativeItems = <MobileWorkspaceTrashEntry>[];
  final textTrashItems = <MobileWorkspaceTrashEntry>[];
  final restoreOrder = <(String, String)>[];
  final blockedTextRestoreIds = <String>{};
  final wrongNativeRestoreIds = <String>{};
  bool nativeTrashListFailed = false;
  int nativeTrashLists = 0;
  int textTrashLists = 0;
  Completer<void>? nativeRestoreGate;

  @override
  bool get supportsWorkspaceNativeTrash => nativeRecoverySupported;
  @override
  bool get supportsWorkspaceCrossVolumeTrash => crossVolumeRecoverySupported;

  @override
  Future<MobileWorkspaceNativeTrashReview> reviewWorkspaceNativeTrash({
    required String workspaceId,
    required String relativePath,
    required bool isDirectory,
  }) async {
    nativeReviews.add((relativePath, isDirectory));
    if (rejectNativeReview) throw StateError('Source changed');
    return MobileWorkspaceNativeTrashReview(
      workspaceId: workspaceId, relativePath: relativePath, isDirectory: isDirectory,
      entryCount: 1, sizeBytes: 5, sha256: 'a' * 64, token: 'b' * 64,
    );
  }

  @override
  Future<MobileWorkspaceTrashEntry> moveWorkspaceNativeToTrash(MobileWorkspaceNativeTrashReview review, {bool allowCrossVolume = false}) async {
    crossVolumeTrashConsents.add(allowCrossVolume);
    nativeMoves.add(review);
    final item = MobileWorkspaceTrashEntry(
      id: '01234567-89ab-cdef-0123-${nativeMoves.length.toRadixString(16).padLeft(12, '0')}',
      relativePath: wrongNativeReceipt ? 'wrong' : review.relativePath,
      sha256: review.sha256, sizeBytes: review.sizeBytes, deletedAtMs: 42,
      isDirectory: review.isDirectory, entryCount: review.entryCount, storage: 'native',
      copyBased: allowCrossVolume,
    );
    if (!wrongNativeReceipt) nativeItems.add(item);
    return item;
  }

  @override
  Future<MobileWorkspaceTrashList> listWorkspaceNativeTrash(String workspaceId) async {
    expect(workspaceId, 'workspace');
    nativeTrashLists++;
    if (nativeTrashListFailed) throw StateError('Native recovery unavailable');
    return MobileWorkspaceTrashList(items: List.of(nativeItems), limit: 64, capacityBytes: 1024 * 1024 * 1024);
  }

  @override
  Future<MobileWorkspaceTrashList> listWorkspaceTextTrash(String workspaceId) async {
    expect(workspaceId, 'workspace');
    textTrashLists++;
    return MobileWorkspaceTrashList(items: List.of(textTrashItems), limit: 64, capacityBytes: 16 * 1024 * 1024);
  }

  @override
  Future<String> restoreWorkspaceTextFromTrash({required String workspaceId, required String trashId}) async {
    expect(workspaceId, 'workspace');
    restoreOrder.add(('text', trashId));
    if (blockedTextRestoreIds.contains(trashId)) {
      throw const MobileRuntimeConflictException(
        code: 'mobile_workspace_trash_restore_conflict', message: 'Destination already exists',
      );
    }
    final item = textTrashItems.singleWhere((entry) => entry.id == trashId);
    textTrashItems.removeWhere((entry) => entry.id == trashId);
    return item.relativePath;
  }

  @override
  Future<String> restoreWorkspaceNativeFromTrash({
    required String workspaceId,
    required MobileWorkspaceTrashEntry item,
    bool allowCrossVolume = false,
  }) async {
    expect(workspaceId, 'workspace');
    crossVolumeRestoreConsents.add(allowCrossVolume);
    nativeRestores.add(item.id);
    restoreOrder.add(('native', item.id));
    if (nativeRestoreGate != null) await nativeRestoreGate!.future;
    if (rejectNativeRestore) throw StateError('Destination occupied');
    if (wrongNativeRestoreIds.contains(item.id)) return 'unexpected';
    nativeItems.removeWhere((entry) => entry.id == item.id);
    return item.relativePath;
  }
  @override
  bool get supportsWorkspaceTextEdit => textMutations;
  @override
  bool get supportsCodexWorkspaceFiles => true;
  @override
  bool get supportsWorkspaceTextRename => textMutations;
  bool regularRenameSupported = false;
  bool badRegularRenameReview = false;
  bool badRegularRenameReceipt = false;
  final regularRenameReviews = <(String, String)>[];
  final regularRenames = <MobileWorkspaceRegularRenameReview>[];

  @override
  bool get supportsWorkspaceRegularRename => regularRenameSupported;

  bool regularMoveSupported = false;
  bool staleRegularMove = false;
  bool badRegularMoveReceipt = false;
  final moveSelections = <String>[];
  final moveReviews = <(String, String, String)>[];
  final regularMoves = <MobileWorkspaceRegularRenameReview>[];

  @override
  bool get supportsWorkspaceRegularMove => regularMoveSupported;

  bool regularCopySupported = false;
  bool rejectRegularCopyReview = false;
  bool badRegularCopyReceipt = false;
  final regularCopySelections = <String>[];
  final regularCopyReviews = <(String, String, String, String)>[];
  final regularCopies = <MobileWorkspaceRegularRenameReview>[];

  @override
  bool get supportsWorkspaceRegularCopy => regularCopySupported;

  bool folderRelocateSupported = false;
  bool rejectFolderReview = false;
  bool badFolderReceipt = false;
  final folderSelections = <String>[];
  final folderReviews = <(String, String, String, String)>[];
  final folderRelocations = <MobileWorkspaceDirectoryRelocationReview>[];
  String? relocatedFolderSource;
  String? relocatedFolderDestination;

  @override
  bool get supportsWorkspaceDirectoryRelocate => folderRelocateSupported;

  bool folderCopySupported = false;
  bool rejectFolderCopyReview = false;
  bool badFolderCopyReceipt = false;
  final folderCopySelections = <String>[];
  final folderCopyReviews = <(String, String, String, String)>[];
  final folderCopies = <MobileWorkspaceDirectoryRelocationReview>[];
  final copiedFolderPaths = <String, String>{};

  @override
  bool get supportsWorkspaceDirectoryCopy => folderCopySupported;

  @override
  Future<MobileWorkspaceDirectoryRelocationReview> selectWorkspaceDirectoryCopy({
    required String workspaceId,
    required String relativePath,
  }) async {
    folderCopySelections.add(relativePath);
    return MobileWorkspaceDirectoryRelocationReview(
      workspaceId: workspaceId, relativePath: relativePath, destination: '',
      entryCount: 1, token: 'c' * 64, totalBytes: 5,
    );
  }

  @override
  Future<MobileWorkspaceDirectoryRelocationReview> reviewWorkspaceDirectoryCopy({
    required MobileWorkspaceDirectoryRelocationReview source,
    required String destinationDirectory,
    required String newName,
  }) async {
    folderCopyReviews.add((source.relativePath, destinationDirectory, newName, source.token));
    if (rejectFolderCopyReview) throw StateError('Folder changed');
    return MobileWorkspaceDirectoryRelocationReview(
      workspaceId: source.workspaceId, relativePath: source.relativePath,
      destination: destinationDirectory.isEmpty ? newName : '$destinationDirectory/$newName',
      entryCount: source.entryCount, token: 'd' * 64, totalBytes: source.totalBytes,
    );
  }

  @override
  Future<String> copyWorkspaceDirectory(MobileWorkspaceDirectoryRelocationReview review) async {
    folderCopies.add(review);
    if (badFolderCopyReceipt) return 'unexpected-folder';
    copiedFolderPaths[review.relativePath] = review.destination;
    return review.destination;
  }

  @override
  Future<MobileWorkspaceDirectoryRelocationReview> selectWorkspaceDirectoryRelocation({
    required String workspaceId,
    required String relativePath,
  }) async {
    folderSelections.add(relativePath);
    return MobileWorkspaceDirectoryRelocationReview(
      workspaceId: workspaceId, relativePath: relativePath, destination: '',
      entryCount: 1, token: 'e' * 64,
    );
  }

  @override
  Future<MobileWorkspaceDirectoryRelocationReview> reviewWorkspaceDirectoryRelocation({
    required MobileWorkspaceDirectoryRelocationReview source,
    required String destinationDirectory,
    required String newName,
  }) async {
    folderReviews.add((source.relativePath, destinationDirectory, newName, source.token));
    if (rejectFolderReview) throw StateError('Folder changed');
    return MobileWorkspaceDirectoryRelocationReview(
      workspaceId: source.workspaceId, relativePath: source.relativePath,
      destination: destinationDirectory.isEmpty ? newName : '$destinationDirectory/$newName',
      entryCount: source.entryCount, token: 'f' * 64,
    );
  }

  @override
  Future<String> relocateWorkspaceDirectory(MobileWorkspaceDirectoryRelocationReview review) async {
    folderRelocations.add(review);
    if (badFolderReceipt) return 'unexpected-folder';
    relocatedFolderSource = review.relativePath;
    relocatedFolderDestination = review.destination;
    return review.destination;
  }

  @override
  Future<MobileWorkspaceRegularMoveSource> selectWorkspaceRegularCopy({
    required String workspaceId,
    required String relativePath,
  }) async {
    regularCopySelections.add(relativePath);
    return MobileWorkspaceRegularMoveSource(
      workspaceId: workspaceId, relativePath: relativePath,
      sizeBytes: 5, token: 'c' * 64,
    );
  }

  @override
  Future<MobileWorkspaceRegularRenameReview> reviewWorkspaceRegularCopy({
    required MobileWorkspaceRegularMoveSource source,
    required String destinationDirectory,
    required String newName,
  }) async {
    regularCopyReviews.add((source.relativePath, destinationDirectory, newName, source.token));
    if (rejectRegularCopyReview) throw StateError('Copy source or target changed');
    return MobileWorkspaceRegularRenameReview(
      workspaceId: source.workspaceId, relativePath: source.relativePath,
      destination: destinationDirectory.isEmpty ? newName : '$destinationDirectory/$newName',
      sizeBytes: source.sizeBytes, token: 'd' * 64,
    );
  }

  @override
  Future<String> copyWorkspaceRegularFile(MobileWorkspaceRegularRenameReview review) async {
    regularCopies.add(review);
    if (badRegularCopyReceipt) return 'unexpected.bin';
    copies[review.destination] = fileContent;
    return review.destination;
  }

  @override
  Future<MobileWorkspaceRegularMoveSource> selectWorkspaceRegularMove({
    required String workspaceId,
    required String relativePath,
  }) async {
    moveSelections.add(relativePath);
    return MobileWorkspaceRegularMoveSource(
      workspaceId: workspaceId, relativePath: relativePath,
      sizeBytes: 5, token: 'a' * 64,
    );
  }

  @override
  Future<MobileWorkspaceRegularRenameReview> reviewWorkspaceRegularMove({
    required MobileWorkspaceRegularMoveSource source,
    required String destinationDirectory,
  }) async {
    moveReviews.add((source.relativePath, destinationDirectory, source.token));
    if (staleRegularMove) throw StateError('Cut source changed');
    final name = source.relativePath.split('/').last;
    return MobileWorkspaceRegularRenameReview(
      workspaceId: source.workspaceId, relativePath: source.relativePath,
      destination: destinationDirectory.isEmpty ? name : '$destinationDirectory/$name',
      sizeBytes: source.sizeBytes, token: 'b' * 64,
    );
  }

  @override
  Future<String> moveWorkspaceRegularFile(MobileWorkspaceRegularRenameReview review) async {
    regularMoves.add(review);
    if (badRegularMoveReceipt) return 'unexpected.bin';
    sourceMoved = true;
    copies[review.destination] = fileContent;
    return review.destination;
  }

  @override
  Future<MobileWorkspaceRegularRenameReview> reviewWorkspaceRegularRename({
    required String workspaceId,
    required String relativePath,
    required String newName,
  }) async {
    regularRenameReviews.add((relativePath, newName));
    return MobileWorkspaceRegularRenameReview(
      workspaceId: workspaceId,
      relativePath: relativePath,
      destination: badRegularRenameReview
          ? 'foreign/file.bin'
          : relativePath.contains('/') ? '${relativePath.substring(0, relativePath.lastIndexOf('/'))}/$newName' : newName,
      sizeBytes: 5,
      token: 'a' * 64,
    );
  }

  @override
  Future<String> renameWorkspaceRegularFile(MobileWorkspaceRegularRenameReview review) async {
    regularRenames.add(review);
    if (badRegularRenameReceipt) return 'foreign/file.bin';
    renames.add((review.relativePath, review.destination.split('/').last, 'host-only'));
    return review.destination;
  }

  @override
  bool get supportsWorkspaceTextMove => textMutations;
  @override
  bool get supportsWorkspaceFileDiff => true;
  @override
  bool get supportsWorkspaceGitDiffArea => scoped;
  @override
  bool get supportsWorkspaceGitFullContext => true;
  @override
  bool get supportsCommittedAiReview => false;
  @override
  bool get supportsWorkingTreeReadingDiff => false;
  @override
  bool get supportsWorkspaceGitPartialStage => false;
  @override
  bool get supportsWorkspaceGitHostedReview => false;
  @override
  bool get supportsWorkspaceGitStage => true;
  @override
  bool get supportsWorkspaceGitBatch => batchSupported;
  @override
  bool get supportsWorkspaceGitStash => false;
  @override
  bool get supportsWorkspaceGitBranchManage => false;
  @override
  bool get supportsWorkspaceGitIntegrate => false;
  @override
  bool get supportsWorkspaceGitSync => false;
  @override
  bool get supportsWorkspaceGitDiscard => true;
  bool ignoreSupported = false;
  bool ignoreFailure = false;
  bool ignoreOverridden = false;
  final ignoreReviews = <String>[];
  final ignoredFiles = <String>[];

  @override
  bool get supportsWorkspaceGitIgnore => ignoreSupported;

  @override
  Future<MobileGitIgnoreReview> reviewWorkspaceGitIgnore(
    String workspaceId,
    String relativePath,
  ) async {
    ignoreReviews.add(relativePath);
    return MobileGitIgnoreReview(
      workspaceId: workspaceId,
      relativePath: relativePath,
      pattern: '/$relativePath',
      token: 'a' * 64,
    );
  }

  @override
  Future<MobileGitIgnoreResult> ignoreWorkspaceGitFile(
    MobileGitIgnoreReview review,
  ) async {
    ignoredFiles.add(review.relativePath);
    if (ignoreFailure) throw StateError('Ignore review expired');
    if (!ignoreOverridden) {
      customChanges = (await loadWorkspaceGitStatus(review.workspaceId))
          .items.where((item) => item.relativePath != review.relativePath).toList();
    }
    return MobileGitIgnoreResult(added: true, ignored: !ignoreOverridden);
  }
  @override
  bool get supportsWorkspaceGitCommit => true;
  @override
  bool get supportsWorkspaceGitHistory => false;

  @override
  Future<MobileGitFileHistoryPage> loadWorkspaceGitFileHistory(
    String workspaceId, {
    required String relativePath,
    MobileGitHistoryCursor? cursor,
    int limit = 60,
  }) async {
    expect(workspaceId, 'workspace');
    historyReads.add((relativePath, cursor?.offset));
    if (cursor != null && staleFileHistory) throw StateError('refs changed');
    return MobileGitFileHistoryPage(
      workspaceId: workspaceId,
      instanceId: 'instance',
      relativePath: relativePath,
      commits: [
        if (cursor == null)
          MobileGitFileHistoryEntry(
            MobileWorkspaceGitCommit(
              id: 'a' * 40,
              summary: 'Merge file changes',
              message: 'Complete merge message',
              author: 'Test Author',
              timestamp: 1700000000,
              parents: ['b' * 40, 'c' * 40],
            ),
            ['b' * 40, 'c' * 40],
          )
        else
          MobileGitFileHistoryEntry(
            MobileWorkspaceGitCommit(
              id: 'b' * 40,
              summary: 'Create original file',
              message: 'Create original file',
              author: 'Test Author',
              timestamp: 1690000000,
              parents: [],
            ),
            [null],
          ),
      ],
      nextCursor: cursor == null
          ? MobileGitHistoryCursor(offset: 1, fingerprint: 'e' * 64)
          : null,
    );
  }

  @override
  Future<MobileWorkspaceGitRevisionPatch> loadWorkspaceGitFileHistoryPatch({
    required String workspaceId,
    required String relativePath,
    required String? baseCommit,
    required String targetCommit,
  }) async {
    expect(workspaceId, 'workspace');
    historyPatches.add((relativePath, baseCommit, targetCommit));
    return MobileWorkspaceGitRevisionPatch(
      baseCommit: baseCommit,
      targetCommit: targetCommit,
      relativePath: wrongHistoryPatch ? 'other.dart' : relativePath,
      patch: '@@ -1 +1 @@\n-old\n+new',
      truncated: false,
      includeBranches: true,
    );
  }

  @override
  Future<MobileWorkspaceDirectoryPage> listWorkspaceDirectory({
    required String workspaceId,
    String relativePath = '',
    int offset = 0,
    int limit = 100,
    bool showHidden = false,
    MobileWorkspaceDirectoryView? view,
  }) async {
    if (workspaceId != 'workspace') throw StateError('Unexpected workspace');
    if (view != null && !directoryViewSupported) throw StateError('Unsupported directory view');
    directories.add((relativePath, showHidden));
    directoryViews.add((offset, view));
    if (unavailableDirectoryPaths.contains(relativePath)) throw StateError('Folder unavailable');
    if (batchEntries case final initial?) {
      final mapped = <String, MobileWorkspaceDirectoryEntry>{
        for (final entry in initial) entry.relativePath: entry,
      };
      void add(String path, bool directory, int bytes) {
        mapped[path] = MobileWorkspaceDirectoryEntry(
          name: path.split('/').last, relativePath: path, isDirectory: directory, sizeBytes: bytes,
        );
      }
      for (final entry in copiedFolderPaths.values) {
        add(entry, true, 5);
      }
      if (relocatedFolderSource != null && relocatedFolderDestination != null) {
        mapped.remove(relocatedFolderSource);
        add(relocatedFolderDestination!, true, 5);
      }
      for (final move in regularMoves) {
        if (copies.containsKey(move.destination)) mapped.remove(move.relativePath);
      }
      for (final rename in regularRenames) {
        if (renames.any((r) => r.$1 == rename.relativePath &&
            r.$2 == rename.destination.split('/').last && r.$3 == 'host-only')) {
          mapped.remove(rename.relativePath);
          add(rename.destination, false, rename.sizeBytes);
        }
      }
      for (final entry in copies.entries) {
        add(entry.key, false, utf8.encode(entry.value).length);
      }
      for (final item in nativeItems) {
        mapped.remove(item.relativePath);
      }
      final items = mapped.values.where((entry) {
        final slash = entry.relativePath.lastIndexOf('/');
        return (slash < 0 ? '' : entry.relativePath.substring(0, slash)) == relativePath;
      }).toList();
      if (view != null) {
        items.removeWhere((entry) => !view.matchesEntry(entry));
        String extension(MobileWorkspaceDirectoryEntry entry) =>
            entry.isDirectory || !entry.name.contains('.') ? '' : entry.name.split('.').last.toLowerCase();
        items.sort((a, b) {
          if (view.foldersFirst && a.isDirectory != b.isDirectory) return a.isDirectory ? -1 : 1;
          if (view.sort == MobileWorkspaceDirectorySort.modified &&
              (a.modifiedAtMs == null) != (b.modifiedAtMs == null)) {
            return a.modifiedAtMs == null ? 1 : -1;
          }
          var comparison = switch (view.sort) {
            MobileWorkspaceDirectorySort.name => a.name.toLowerCase().compareTo(b.name.toLowerCase()),
            MobileWorkspaceDirectorySort.size => a.sizeBytes.compareTo(b.sizeBytes),
            MobileWorkspaceDirectorySort.extension => extension(a).compareTo(extension(b)),
            MobileWorkspaceDirectorySort.modified => (a.modifiedAtMs ?? 0).compareTo(b.modifiedAtMs ?? 0),
          };
          if (comparison == 0) comparison = a.name.toLowerCase().compareTo(b.name.toLowerCase());
          if (comparison == 0) comparison = a.name.compareTo(b.name);
          return view.descending ? -comparison : comparison;
        });
      }
      final page = items.skip(offset).take(limit).toList();
      return MobileWorkspaceDirectoryPage(
        items: page, nextOffset: offset + page.length, hasMore: offset + page.length < items.length,
      );
    }
    if (relocatedFolderSource != null || copiedFolderPaths.isNotEmpty || nativeItems.isNotEmpty) {
      final old = relocatedFolderSource;
      final target = relocatedFolderDestination;
      String rewrite(String path) => old != null && (path == old || path.startsWith('$old/'))
          ? '$target${path.substring(old.length)}' : path;
      final paths = ['src', 'src/nested', 'src/nested/leaf.dart'];
      final items = <MobileWorkspaceDirectoryEntry>[];
      for (final path in paths) {
        final rewritten = rewrite(path);
        final destinations = <String>[rewritten];
        for (final copy in copiedFolderPaths.entries) {
          if (rewritten == copy.key || rewritten.startsWith('${copy.key}/')) {
            destinations.add('${copy.value}${rewritten.substring(copy.key.length)}');
          }
        }
        for (final destination in destinations) {
          if (nativeItems.any((item) => destination == item.relativePath ||
              destination.startsWith('${item.relativePath}/'))) {
            continue;
          }
          final slash = destination.lastIndexOf('/');
          if ((slash < 0 ? '' : destination.substring(0, slash)) == relativePath) {
            items.add(MobileWorkspaceDirectoryEntry(
              name: destination.split('/').last, relativePath: destination,
              isDirectory: !path.endsWith('leaf.dart'), sizeBytes: 5,
            ));
          }
        }
      }
      return MobileWorkspaceDirectoryPage(items: items, nextOffset: items.length, hasMore: false);
    }
    final name = switch (relativePath) {
      '' => 'src',
      'src' => 'nested',
      _ => renames.isEmpty ? 'leaf.dart' : renames.last.$2,
    };
    final localCopies = copies.entries.where((entry) {
      final slash = entry.key.lastIndexOf('/');
      return (slash < 0 ? '' : entry.key.substring(0, slash)) == relativePath;
    }).toList();
    return MobileWorkspaceDirectoryPage(
      items: [
        if (!(sourceMoved && relativePath == 'src/nested'))
          MobileWorkspaceDirectoryEntry(
            name: name,
            relativePath: relativePath.isEmpty ? name : '$relativePath/$name',
            isDirectory: relativePath != 'src/nested',
            sizeBytes: 5,
          ),
        for (final entry in localCopies)
          MobileWorkspaceDirectoryEntry(
            name: entry.key.split('/').last,
            relativePath: entry.key,
            isDirectory: false,
            sizeBytes: utf8.encode(entry.value).length,
          ),
      ],
      nextOffset:
          (sourceMoved && relativePath == 'src/nested' ? 0 : 1) +
          localCopies.length,
      hasMore: false,
    );
  }

  @override
  Future<MobileWorkspaceFileRange> readWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    String? cwd,
    int offset = 0,
    int length = maxMobileWorkspaceFileRangeBytes,
  }) async {
    expect(workspaceId, 'workspace');
    fileReads.add(relativePath);
    if (imageBytes[relativePath] case final image?) {
      imageReadRanges.add((relativePath, offset, length));
      final end = (offset + length).clamp(0, image.length);
      return MobileWorkspaceFileRange(
        relativePath: wrongReadPath ? 'other.png' : relativePath,
        offset: offset, nextOffset: end, totalBytes: image.length,
        mimeType: 'image/png', isText: false, bytes: image.sublist(offset, end),
      );
    }
    final bytes = utf8.encode(copies[relativePath] ?? fileContent);
    return MobileWorkspaceFileRange(
      relativePath: wrongReadPath ? 'another.dart' : relativePath,
      offset: offset,
      nextOffset: bytes.length,
      totalBytes: bytes.length,
      mimeType: binaryFile ? 'application/octet-stream' : 'text/plain',
      isText: !binaryFile,
      bytes: bytes,
    );
  }

  @override
  Future<MobileWorkspaceTextSaveResult> createWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String text,
  }) async {
    expect(workspaceId, 'workspace');
    copyRequests++;
    if (copies.containsKey(relativePath) ||
        relativePath == 'src/nested/leaf.dart') {
      throw const MobileRuntimeConflictException(
        code: 'mobile_workspace_file_exists',
        message: 'exists',
      );
    }
    copies[relativePath] = text;
    return MobileWorkspaceTextSaveResult(
      relativePath: wrongCopyReceipt ? 'another.dart' : relativePath,
      sha256: crypto.sha256.convert(utf8.encode(text)).toString(),
      sizeBytes: utf8.encode(text).length,
    );
  }

  @override
  Future<String> moveWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String destinationDirectory,
    required String expectedSha256,
  }) async {
    expect(workspaceId, 'workspace');
    expect(relativePath, 'src/nested/leaf.dart');
    moves.add((relativePath, destinationDirectory, expectedSha256));
    final target = destinationDirectory.isEmpty
        ? 'leaf.dart'
        : '$destinationDirectory/leaf.dart';
    if (sourceMoved ||
        copies.containsKey(target) ||
        expectedSha256 !=
            crypto.sha256.convert(utf8.encode(fileContent)).toString()) {
      throw const MobileRuntimeConflictException(
        code: 'mobile_workspace_file_move_conflict',
        message: 'source changed or destination exists',
      );
    }
    sourceMoved = true;
    copies[target] = fileContent;
    return wrongMoveReceipt ? 'wrong/path.dart' : target;
  }

  @override
  Future<String> renameWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String newName,
    required String expectedSha256,
  }) async {
    expect(workspaceId, 'workspace');
    renames.add((relativePath, newName, expectedSha256));
    return relativePath.substring(0, relativePath.lastIndexOf('/') + 1) +
        newName;
  }

  @override
  Future<MobileWorkspaceGitStatus> loadWorkspaceGitStatus(
    String workspaceId, {
    bool initial = false,
  }) async => MobileWorkspaceGitStatus(
    items:
        customChanges ??
        const [
          MobileWorkspaceGitStatusEntry(
            relativePath: 'src/main.dart',
            status: 'modified',
            staged: true,
            unstaged: true,
          ),
          MobileWorkspaceGitStatusEntry(
            relativePath: 'new.txt',
            status: 'added',
            untracked: true,
            unstaged: true,
          ),
        ],
    truncated: false,
  );

  @override
  Future<MobileWorkspaceFileDiff> diffWorkspaceFileArea({
    required String workspaceId,
    required String relativePath,
    required MobileGitDiffArea area,
    bool fullContext = false,
  }) async {
    areas.add((relativePath, area, fullContext));
    return MobileWorkspaceFileDiff(
      relativePath: relativePath,
      patch: '@@ -1 +1 @@\n-old\n+${area.name}',
      truncated: false,
      fullContext: fullContext,
      area: wrongArea ? 'incorrect' : area.name,
    );
  }

  @override
  Future<MobileWorkspaceFileDiff> diffWorkspaceFile({
    required String workspaceId,
    required String relativePath,
  }) async {
    combinedReads++;
    return MobileWorkspaceFileDiff(
      relativePath: relativePath,
      patch: '@@ -1 +1 @@\n-old\n+combined',
      truncated: false,
    );
  }

  @override
  Future<void> stageWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    required bool stage,
  }) async {
    stages.add((relativePath, stage));
  }

  @override
  Future<void> stageWorkspaceFiles({
    required String workspaceId,
    required List<String> relativePaths,
    required bool stage,
  }) async {
    expect(workspaceId, 'workspace');
    batches.add((List.of(relativePaths), stage));
    if (batchGate != null) await batchGate!.future;
    if (batchFailed) throw TimeoutException('Acknowledgement lost');
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

class _Connection extends HostConnectionController {
  _Connection(this.resolveClient);
  final MobileRuntimeClient Function() resolveClient;
  @override
  Future<MobileRuntimeClient> build(String hostId) async => resolveClient();
}

Future<GlobalKey<NavigatorState>> _mount(
  WidgetTester tester,
  _Host host,
  Widget page, {
  ValueNotifier<_Host>? connection,
}) async {
  tester.view.physicalSize = const Size(320, 740);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  final catalog = FakeTerminalClient();
  addTearDown(catalog.dispose);
  final navigator = GlobalKey<NavigatorState>();
  final observer = AleraRouteObserver();
  await tester.pumpWidget(
    ProviderScope(
      overrides: [
        hostConnectionControllerProvider.overrideWith2(
          (_) => _Connection(() => connection?.value ?? host),
        ),
        workspaceClientProvider('host').overrideWith((_) async => catalog),
      ],
      child: MaterialApp(
        navigatorKey: navigator,
        navigatorObservers: [observer],
        theme: buildAleraMobileDarkTheme().copyWith(
          platform: TargetPlatform.android,
        ),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(context)
              .copyWith(textScaler: TextScaler.linear(1.25)),
          child: AleraEdgeBackNavigation(
            navigatorKey: navigator,
            routeObserver: observer,
            child: child!,
          ),
        ),
        home: const Scaffold(body: Text('Home')),
      ),
    ),
  );
  await tester.pumpAndSettle();
  unawaited(
    navigator.currentState!.push<void>(MaterialPageRoute(builder: (_) => page)),
  );
  await tester.pumpAndSettle();
  return navigator;
}

Future<void> _tap(WidgetTester tester, Finder finder) async {
  final sheetLists = find.descendant(
    of: find.byType(BottomSheet),
    matching: find.byType(ListView),
  );
  final visibleLists = find.byType(ListView);
  final targetList = sheetLists.evaluate().length == 1
      ? sheetLists
      : visibleLists.evaluate().length == 1 ? visibleLists : null;
  if (finder.evaluate().isEmpty && targetList != null) {
    final scrollable = find
        .descendant(
          of: targetList,
          matching: find.byType(Scrollable),
        )
        .first;
    final position = tester.state<ScrollableState>(scrollable).position;
    position.jumpTo(position.minScrollExtent);
    await tester.pumpAndSettle();
    await tester.scrollUntilVisible(finder, 160, scrollable: scrollable);
  }
  await tester.ensureVisible(finder);
  await tester.pumpAndSettle();
  await tester.tap(finder);
  await tester.pumpAndSettle();
}

Future<void> _edge(WidgetTester tester, {bool right = false}) async {
  final width = tester.view.physicalSize.width / tester.view.devicePixelRatio;
  final direction = right ? -1.0 : 1.0;
  final route = ModalRoute.of(tester.element(find.byType(Scaffold).last));
  final previewsPage = route is PageRoute<dynamic> && route.popGestureEnabled;
  final gesture = await tester.startGesture(Offset(right ? width - 4 : 4, 240));
  await gesture.moveBy(Offset(direction * 40, 0));
  await tester.pump();
  await gesture.moveBy(Offset(direction * 110, 0));
  await tester.pump();
  if (route is PageRoute<dynamic>) {
    final slide = AleraBackSlide.of(route);
    if (previewsPage) {
      expect(slide.value * direction, greaterThan(0.2));
      expect(find.byWidgetPredicate((w) =>
          w is FractionalTranslation && w.translation.dx * direction > 0.2),
          findsWidgets);
    } else {
      expect(slide.value, 0);
    }
  }
  await gesture.up();
  await tester.pumpAndSettle();
}

const _browser = WorkspaceDirectoryBrowserScreen(
  hostId: 'host',
  workspaceId: 'workspace',
  workspaceName: 'Alera project',
);
const _recovery = WorkspaceTrashScreen(hostId: 'host', workspaceId: 'workspace');
const _status = WorkspaceGitStatusScreen(
  hostId: 'host',
  workspaceId: 'workspace',
  workspaceName: 'Alera project',
);

class _ResultCursor implements MobileWorkspaceContentCursorClient {
  final requests = <int>[];
  final pages = <Completer<MobileWorkspaceContentCursorPage>>[];
  int cancelled = 0;
  static const session = MobileWorkspaceContentCursorSession(
    id: '12345678-1234-1234-1234-123456789abc',
    workspaceId: 'workspace',
  );
  @override
  bool get supportsWorkspaceContentCursor => true;
  @override
  Future<MobileWorkspaceContentCursorSession> startWorkspaceContentCursor({
    required String workspaceId,
    required String query,
    bool caseSensitive = false,
  }) async => session;

  @override
  Future<MobileWorkspaceContentCursorPage> nextWorkspaceContentCursor(
    MobileWorkspaceContentCursorSession session,
    int page,
  ) {
    requests.add(page);
    final pending = Completer<MobileWorkspaceContentCursorPage>();
    pages.add(pending);
    return pending.future;
  }

  @override
  Future<void> cancelWorkspaceContentCursor(
    MobileWorkspaceContentCursorSession session,
  ) async {
    cancelled++;
  }
}

MobileWorkspaceContentHit _hit(String path, int line, {bool stale = false}) =>
    MobileWorkspaceContentHit(
      relativePath: path,
      line: line,
      column: 1,
      matched: 'needle',
      before: '',
      after: line == 2 ? ' again' : '',
      textSha256: stale
          ? 'a' * 64
          : crypto.sha256.convert(utf8.encode(_Host.content)).toString(),
    );

MobileWorkspaceContentCursorPage _page(
  List<MobileWorkspaceContentHit> hits,
  int total, {
  bool done = false,
}) => MobileWorkspaceContentCursorPage(
  result: MobileWorkspaceContentSearchResult(
    items: hits,
    scannedFiles: total,
    skippedFiles: 0,
    limited: false,
  ),
  totalMatches: total,
  done: done,
);

Future<void> _openFileActions(WidgetTester tester) async {
  await _tap(tester, find.byKey(const ValueKey('src')));
  await _tap(tester, find.byKey(const ValueKey('src/nested')));
  await tester.longPress(find.byKey(const ValueKey('src/nested/leaf.dart')));
  await tester.pumpAndSettle();
}

_Host _batchHost({int fileCount = 2}) => _Host()
  ..batchEntries = [
    const MobileWorkspaceDirectoryEntry(name: 'assets', relativePath: 'assets', isDirectory: true, sizeBytes: 5),
    const MobileWorkspaceDirectoryEntry(name: 'target', relativePath: 'target', isDirectory: true, sizeBytes: 5),
    for (var i = 0; i < fileCount; i++)
      MobileWorkspaceDirectoryEntry(name: 'file$i.bin', relativePath: 'file$i.bin', isDirectory: false, sizeBytes: 5),
  ]
  ..regularCopySupported = true
  ..regularMoveSupported = true
  ..regularRenameSupported = true
  ..folderCopySupported = true
  ..folderRelocateSupported = true
  ..nativeRecoverySupported = true;

Future<void> _selectExplorerBatch(WidgetTester tester, List<String> paths) async {
  await _tap(tester, find.byTooltip('Select items'));
  for (final path in paths) {
    await _tap(tester, find.byKey(ValueKey<String>(path)));
  }
}

MobileWorkspaceTrashEntry _recoveryItem(int id, String path, {
  bool native = true, bool folder = false, bool copied = false, int? timestamp, String? sha,
}) => MobileWorkspaceTrashEntry(
  id: '01234567-89ab-cdef-0123-${id.toRadixString(16).padLeft(12, '0')}',
  relativePath: path, sha256: sha ?? 'a' * 64, sizeBytes: 5,
  deletedAtMs: timestamp ?? (10000 - id),
  storage: native ? 'native' : 'text', isDirectory: folder, entryCount: folder ? 3 : 1,
  copyBased: copied,
);

Finder _recoveryRow(MobileWorkspaceTrashEntry item) =>
    find.byKey(ValueKey<String>(item.isNative ? 'native:${item.id}' : item.id));

Future<void> _selectRecovery(WidgetTester tester, List<MobileWorkspaceTrashEntry> items) async {
  await _tap(tester, find.byTooltip('Select recovery items'));
  for (final item in items) {
    await _tap(tester, _recoveryRow(item));
  }
}

Future<Uint8List> _testPng() async {
  final recorder = ui.PictureRecorder();
  ui.Canvas(recorder).drawColor(const ui.Color(0xff336699), ui.BlendMode.src);
  final picture = recorder.endRecording();
  final image = await picture.toImage(320, 160);
  try {
    final bytes = (await image.toByteData(format: ui.ImageByteFormat.png))!;
    return bytes.buffer.asUint8List(bytes.offsetInBytes, bytes.lengthInBytes);
  } finally {
    image.dispose();
    picture.dispose();
  }
}

Future<void> _waitForDecodedImage(WidgetTester tester, Finder finder) async {
  for (var i = 0; i < 80 && finder.evaluate().isEmpty; i++) {
    await tester.runAsync(() async {
      await Future<void>.delayed(const Duration(milliseconds: 15));
    });
    await tester.pump(const Duration(milliseconds: 20));
  }
  expect(finder, findsOneWidget);
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => FlutterSecureStorage.setMockInitialValues({}));
  testWidgets('Explorer ZIP selection and folder entry points review only the exact eligible tree', (tester) async {
    const folder = MobileWorkspaceDirectoryEntry(name: 'assets', relativePath: 'assets', isDirectory: true, sizeBytes: 0);
    const file = MobileWorkspaceDirectoryEntry(name: 'report.pdf', relativePath: 'report.pdf', isDirectory: false, sizeBytes: 5);
    const child = MobileWorkspaceDirectoryEntry(name: 'photo.png', relativePath: 'assets/photo.png', isDirectory: false, sizeBytes: 10);
    const empty = MobileWorkspaceDirectoryEntry(name: 'empty', relativePath: 'assets/empty', isDirectory: true, sizeBytes: 0);
    const other = MobileWorkspaceDirectoryEntry(name: 'other.txt', relativePath: 'other.txt', isDirectory: false, sizeBytes: 9);
    final host = _batchHost()..batchEntries = [folder, file, child, empty, other];
    final nav = await _mount(tester, host, _browser);
    await _selectExplorerBatch(tester, ['assets', 'report.pdf']);
    await _tap(tester, find.byKey(const ValueKey('directory-batch-zip')));
    expect(find.text('workspace-selection.zip'), findsOneWidget);
    expect(find.text('Review ZIP contents'), findsOneWidget);
    expect(host.fileReads, isEmpty);
    await _tap(tester, find.text('Review ZIP contents'));
    expect(find.text('2 files · 2 folders'), findsOneWidget);
    expect(find.text('Download ZIP'), findsOneWidget);
    expect(host.fileReads, isEmpty);
    await _tap(tester, find.text('View archive contents'));
    expect(find.text('assets/photo.png'), findsOneWidget);
    expect(find.text('other.txt'), findsNothing);
    nav.currentState!.pop();
    await tester.pumpAndSettle();
    nav.currentState!.pop();
    await tester.pumpAndSettle();
    await _edge(tester);
    await _tap(tester, find.byTooltip('Actions for assets'));
    await _tap(tester, find.text('Export folder as ZIP'));
    expect(find.text('assets.zip'), findsOneWidget);
    expect(host.fileReads, isEmpty);
    nav.currentState!.pop();
    await tester.pumpAndSettle();
    await _tap(tester, find.byTooltip('Actions for assets'));
    await _tap(tester, find.text('Folder details'));
    await _tap(tester, find.text('Export folder as ZIP'));
    expect(find.text('assets.zip'), findsOneWidget);
    expect(host.fileReads, isEmpty);
  });

  testWidgets('Explorer downloads are explicit from actions, details and media toolbar', (tester) async {
    const entry = MobileWorkspaceDirectoryEntry(name: 'clip.mp4',
      relativePath: 'clip.mp4', isDirectory: false, sizeBytes: 12 * 1024 * 1024);
    final host = _batchHost()..batchEntries = [entry];
    final nav = await _mount(tester, host, _browser);
    await _tap(tester, find.byTooltip('Actions for clip.mp4'));
    await _tap(tester, find.text('Download / export file'));
    expect(find.byKey(const ValueKey('workspace-export-download')), findsOneWidget);
    expect(host.fileReads, isEmpty);
    nav.currentState!.pop();
    await tester.pumpAndSettle();
    await _tap(tester, find.byTooltip('Actions for clip.mp4'));
    await _tap(tester, find.text('File details'));
    await _tap(tester, find.text('Download / export file'));
    expect(find.byKey(const ValueKey('workspace-export-download')), findsOneWidget);
    expect(host.fileReads, isEmpty);
    nav.currentState!.pop();
    await tester.pumpAndSettle();
    await _tap(tester, find.byKey(const ValueKey('clip.mp4')));
    expect(find.byType(WorkspaceMediaPreviewScreen), findsOneWidget);
    await _tap(tester, find.byTooltip('Download / export file'));
    expect(find.byKey(const ValueKey('workspace-export-download')), findsOneWidget);
    expect(host.fileReads, isEmpty);
    nav.currentState!.pop();
    await tester.pumpAndSettle();
    nav.currentState!.pop();
    await tester.pumpAndSettle();
  });
  testWidgets('Explorer opens media without downloading and retires preview on Host replacement', (tester) async {
    const entry = MobileWorkspaceDirectoryEntry(name: 'clip.mp4',
      relativePath: 'clip.mp4', isDirectory: false, sizeBytes: 12 * 1024 * 1024);
    final host = _batchHost()..batchEntries = [entry];
    final replacement = _batchHost()..batchEntries = [entry];
    final connection = ValueNotifier(host);
    addTearDown(connection.dispose);
    final nav = await _mount(tester, host, _browser, connection: connection);
    final container = ProviderScope.containerOf(tester.element(find.byType(WorkspaceDirectoryBrowserScreen)));
    await _tap(tester, find.byTooltip('Actions for clip.mp4'));
    await _tap(tester, find.text('File details'));
    expect(find.text('video/mp4'), findsOneWidget);
    expect(host.fileReads, isEmpty);
    await _tap(tester, find.widgetWithText(FilledButton, 'Open media'));
    expect(find.byType(WorkspaceMediaPreviewScreen), findsOneWidget);
    expect(find.byType(WorkspaceFileViewerScreen), findsNothing);
    expect(host.fileReads, isEmpty);
    connection.value = replacement;
    container.invalidate(hostConnectionControllerProvider('host'));
    await tester.pumpAndSettle();
    await tester.pump(const Duration(milliseconds: 500));
    expect(find.text('Connection or folder changed. Reopen the media.'), findsOneWidget);
    expect(host.fileReads, isEmpty);
    expect(replacement.fileReads, isEmpty);
    nav.currentState!.pop();
    await tester.pumpAndSettle();
  });

  testWidgets('Explorer grid reuses Host video thumbnail and metadata without reading original media', (tester) async {
    final png = (await tester.runAsync(_testPng))!;
    final reduced = (await tester.runAsync(() async {
      final codec = await ui.instantiateImageCodec(png, targetWidth: 192, targetHeight: 96);
      final image = (await codec.getNextFrame()).image;
      final data = (await image.toByteData(format: ui.ImageByteFormat.png))!;
      image.dispose();
      codec.dispose();
      return data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes);
    }))!;
    const video = MobileWorkspaceDirectoryEntry(name: 'clip.mp4',
        relativePath: 'clip.mp4', isDirectory: false, sizeBytes: 64 * 1024 * 1024);
    const audio = MobileWorkspaceDirectoryEntry(name: 'sound.wav',
        relativePath: 'sound.wav', isDirectory: false, sizeBytes: 2048);
    final host = _batchHost()
      ..mediaPreviewSupported = true
      ..batchEntries = [video, audio]
      ..mediaReceipt = MobileWorkspaceMediaReceipt(
        mimeType: 'video/mp4', width: 1920, height: 960,
        durationMs: 63000, videoCodec: 'h264', audioCodec: 'aac',
        sampleRate: 48000, channels: 2,
        thumbnail: MobileWorkspaceMediaFrame(bytes: reduced, width: 192, height: 96),
      );
    await _mount(tester, host, _browser);
    expect(host.mediaPreviews, isEmpty);
    await _tap(tester, find.byTooltip('Sort and filter'));
    await _tap(tester, find.byKey(const ValueKey('directory-display-mode')));
    await _tap(tester, find.text('Grid').last);
    await _tap(tester, find.widgetWithText(FilledButton, 'Apply'));
    await _waitForDecodedImage(tester, find.byKey(const ValueKey('directory-thumbnail:clip.mp4')));
    expect(find.byKey(const ValueKey('directory-duration:clip.mp4')), findsOneWidget);
    expect(find.text('1:03'), findsOneWidget);
    expect(host.mediaPreviews, [('clip.mp4', 192)]);
    expect(host.fileReads, isEmpty);
    await _tap(tester, find.byTooltip('Actions for clip.mp4'));
    await _tap(tester, find.text('File details'));
    expect(find.byKey(const ValueKey('file-details-video')), findsOneWidget);
    expect(find.text('1920 × 960 px'), findsOneWidget);
    expect(find.text('h264'), findsOneWidget);
    expect(find.text('aac'), findsOneWidget);
    expect(find.text('48000 Hz'), findsOneWidget);
    expect(host.mediaPreviews, [('clip.mp4', 192)]);
    await _tap(tester, find.text('Close'));
    host.mediaReceipt = const MobileWorkspaceMediaReceipt(
        mimeType: 'audio/wav', durationMs: 2000, audioCodec: 'pcm_s16le',
        sampleRate: 48000, channels: 1);
    await _tap(tester, find.byTooltip('Actions for sound.wav'));
    await _tap(tester, find.text('File details'));
    expect(host.mediaPreviews, [('clip.mp4', 192)]);
    final load = find.byKey(const ValueKey('file-details-preview'));
    await tester.ensureVisible(load);
    await _tap(tester, load);
    expect(find.text('0:02'), findsOneWidget);
    expect(find.text('pcm_s16le'), findsOneWidget);
    expect(host.mediaPreviews, [('clip.mp4', 192), ('sound.wav', 0)]);
    expect(host.fileReads, isEmpty);
    await _tap(tester, find.text('Close'));
  });

  testWidgets('Explorer keeps legacy media icons and playback without requesting Host media inspection', (tester) async {
    final host = _batchHost()..batchEntries = [
      const MobileWorkspaceDirectoryEntry(name: 'clip.mp4', relativePath: 'clip.mp4',
          isDirectory: false, sizeBytes: 64 * 1024 * 1024),
    ];
    await _mount(tester, host, _browser);
    await _tap(tester, find.byTooltip('Sort and filter'));
    await _tap(tester, find.byKey(const ValueKey('directory-display-mode')));
    await _tap(tester, find.text('Grid').last);
    await _tap(tester, find.widgetWithText(FilledButton, 'Apply'));
    expect(find.byKey(const ValueKey('directory-thumbnail:clip.mp4')), findsNothing);
    expect(host.mediaPreviews, isEmpty);
    await _tap(tester, find.byTooltip('Actions for clip.mp4'));
    await _tap(tester, find.text('File details'));
    expect(find.text('Host media inspection unavailable. Playback may still be supported.'), findsOneWidget);
    expect(find.byKey(const ValueKey('file-details-preview')), findsNothing);
    expect(host.fileReads, isEmpty);
    await _tap(tester, find.text('Close'));
  });

  testWidgets('Explorer Host media uses reduced preview for large raster files, never reads original bytes', (tester) async {
    final png = (await tester.runAsync(_testPng))!;
    final entry = const MobileWorkspaceDirectoryEntry(name: 'large.png', relativePath: 'large.png',
        isDirectory: false, sizeBytes: 12 * 1024 * 1024, modifiedAtMs: 1234);
    final host = _batchHost()..imagePreviewSupported = true
      ..batchEntries = [
        entry,
        const MobileWorkspaceDirectoryEntry(name: 'huge.png', relativePath: 'huge.png',
            isDirectory: false, sizeBytes: 33 * 1024 * 1024),
      ];
    // The fixture is a real PNG reduced to a valid 192x96 frame.
    final reduced = (await tester.runAsync(() async {
      final codec = await ui.instantiateImageCodec(png, targetWidth: 192, targetHeight: 96);
      final image = (await codec.getNextFrame()).image;
      final data = (await image.toByteData(format: ui.ImageByteFormat.png))!;
      image.dispose();
      codec.dispose();
      return data.buffer.asUint8List(data.offsetInBytes, data.lengthInBytes);
    }))!;
    host.hostImageReceipt = MobileWorkspaceImageReceipt(
      bytes: reduced, width: 6000, height: 3000, previewWidth: 192, previewHeight: 96, mimeType: 'image/png',
    );
    final nav = await _mount(tester, host, _browser);
    await _tap(tester, find.byTooltip('Sort and filter'));
    await _tap(tester, find.byKey(const ValueKey('directory-display-mode')));
    await _tap(tester, find.text('Grid').last);
    await _tap(tester, find.widgetWithText(FilledButton, 'Apply'));
    await _waitForDecodedImage(tester, find.byKey(const ValueKey('directory-thumbnail:large.png')));
    expect(host.hostImagePreviews, [('large.png', 192)]);
    expect(host.fileReads, isEmpty);
    expect(find.byKey(const ValueKey('directory-thumbnail:huge.png')), findsNothing);
    await _tap(tester, find.byTooltip('Actions for large.png'));
    await _tap(tester, find.text('File details'));
    expect(find.text('6000 × 3000 px'), findsOneWidget);
    expect(host.hostImagePreviews, [('large.png', 192)]);
    await _tap(tester, find.text('Close'));
    await tester.tap(find.byKey(const ValueKey('large.png')));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    await _waitForDecodedImage(tester, find.byKey(const ValueKey('large-host-image-preview')));
    expect(find.byType(InteractiveViewer), findsOneWidget);
    expect(host.hostImagePreviews, [('large.png', 192), ('large.png', 768)]);
    expect(host.fileReads, isEmpty);
    await _tap(tester, find.byTooltip('Reset image zoom'));
    nav.currentState!.pop();
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('directory-thumbnail:large.png')), findsOneWidget);
  });

  testWidgets('Explorer media grid shows a real bounded thumbnail and leaves large and non-image files unread', (tester) async {
    final png = (await tester.runAsync(_testPng))!;
    final host = _batchHost()..batchEntries = [
      MobileWorkspaceDirectoryEntry(name: 'a.png', relativePath: 'a.png',
          isDirectory: false, sizeBytes: png.length, modifiedAtMs: 1234),
      const MobileWorkspaceDirectoryEntry(name: 'big.png', relativePath: 'big.png', isDirectory: false, sizeBytes: 300000),
      const MobileWorkspaceDirectoryEntry(name: 'movie.mp4', relativePath: 'movie.mp4', isDirectory: false, sizeBytes: 500),
    ]..imageBytes['a.png'] = png;
    await _mount(tester, host, _browser);
    expect(host.fileReads, isEmpty);
    await _tap(tester, find.byTooltip('Sort and filter'));
    await _tap(tester, find.byKey(const ValueKey('directory-display-mode')));
    await _tap(tester, find.text('Grid').last);
    await _tap(tester, find.widgetWithText(FilledButton, 'Apply'));
    final image = find.byKey(const ValueKey('directory-thumbnail:a.png'));
    await _waitForDecodedImage(tester, image);
    expect(host.fileReads, ['a.png']);
    expect(host.imageReadRanges, [('a.png', 0, png.length)]);
    expect(find.byKey(const ValueKey('directory-thumbnail:big.png')), findsNothing);
    await _tap(tester, find.byTooltip('Actions for a.png'));
    await _tap(tester, find.text('File details'));
    expect(find.byKey(const ValueKey('file-details-image')), findsOneWidget);
    expect(find.text('320 × 160 px'), findsOneWidget);
    expect(find.text('image/png'), findsOneWidget);
    expect(host.fileReads, ['a.png']);
    await _tap(tester, find.text('Close'));
    expect(image, findsOneWidget);
    expect(host.fileReads, ['a.png']);
  });

  testWidgets('Explorer media details supports explicit image preview and reports folder metadata without reading it', (tester) async {
    final png = (await tester.runAsync(_testPng))!;
    final host = _batchHost()..batchEntries = [
      const MobileWorkspaceDirectoryEntry(name: 'assets', relativePath: 'assets', isDirectory: true, sizeBytes: 0),
      MobileWorkspaceDirectoryEntry(name: 'a.png', relativePath: 'a.png', isDirectory: false,
          sizeBytes: png.length, modifiedAtMs: 1700000000000),
    ]..imageBytes['a.png'] = png;
    await _mount(tester, host, _browser);
    await _tap(tester, find.byTooltip('Actions for assets'));
    await _tap(tester, find.text('Folder details'));
    expect(find.text('Folder size not calculated'), findsOneWidget);
    expect(find.text('Unavailable on this Host'), findsOneWidget);
    expect(host.fileReads, isEmpty);
    await _tap(tester, find.text('Close'));
    await _tap(tester, find.byTooltip('Actions for a.png'));
    await _tap(tester, find.text('File details'));
    expect(find.text('Image dimensions'), findsNothing);
    expect(host.fileReads, isEmpty);
    final preview = find.byKey(const ValueKey('file-details-preview'));
    await tester.ensureVisible(preview);
    await tester.tap(preview);
    await tester.pump();
    await _waitForDecodedImage(tester, find.byKey(const ValueKey('file-details-image')));
    expect(find.text('320 × 160 px'), findsOneWidget);
    expect(host.imageReadRanges, [('a.png', 0, png.length)]);
    await _tap(tester, find.text('Close'));
    expect(find.byType(WorkspaceFileViewerScreen), findsNothing);
  });

  testWidgets('Explorer media details cannot read or open a file after the paired Host changes', (tester) async {
    final png = (await tester.runAsync(_testPng))!;
    final entry = MobileWorkspaceDirectoryEntry(name: 'a.png', relativePath: 'a.png',
        isDirectory: false, sizeBytes: png.length);
    final host = _batchHost()..batchEntries = [entry]..imageBytes['a.png'] = png;
    final replacement = _batchHost()..batchEntries = [entry]..imageBytes['a.png'] = png;
    final connection = ValueNotifier(host);
    addTearDown(connection.dispose);
    await _mount(tester, host, _browser, connection: connection);
    await _tap(tester, find.byTooltip('Actions for a.png'));
    await _tap(tester, find.text('File details'));
    final container = ProviderScope.containerOf(tester.element(find.byType(WorkspaceDirectoryBrowserScreen)));
    connection.value = replacement;
    container.invalidate(hostConnectionControllerProvider('host'));
    await tester.pumpAndSettle();
    final preview = find.byKey(const ValueKey('file-details-preview'));
    await tester.ensureVisible(preview);
    await tester.tap(preview, warnIfMissed: false);
    await tester.pumpAndSettle();
    expect(host.fileReads, isEmpty);
    expect(replacement.fileReads, isEmpty);
    await tester.tap(find.widgetWithText(FilledButton, 'Open file'), warnIfMissed: false);
    await tester.pumpAndSettle();
    expect(find.byType(WorkspaceFileViewerScreen), findsNothing);
  });

  testWidgets('Folder view sorts across complete paginated directory on the Host', (tester) async {
    final host = _batchHost()..directoryViewSupported = true..batchEntries = [
      for (var i = 0; i < 105; i++)
        MobileWorkspaceDirectoryEntry(name: 'file$i.bin', relativePath: 'file$i.bin',
            isDirectory: false, sizeBytes: i, modifiedAtMs: 1000 + i),
    ];
    await _mount(tester, host, _browser);
    await _tap(tester, find.byTooltip('Sort and filter'));
    await _tap(tester, find.byKey(const ValueKey('directory-sort-mode')));
    await _tap(tester, find.text('Size').last);
    await _tap(tester, find.widgetWithText(SwitchListTile, 'Descending'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Apply'));
    expect(host.directoryViews.last.$2?.sort, MobileWorkspaceDirectorySort.size);
    expect(host.directoryViews.last.$2?.descending, isTrue);
    expect(find.byKey(const ValueKey('file104.bin')), findsOneWidget);
    expect(tester.getTopLeft(find.byKey(const ValueKey('file104.bin'))).dy,
        lessThan(tester.getTopLeft(find.byKey(const ValueKey('file103.bin'))).dy));
    final scroll = tester.widget<ListView>(find.byType(ListView)).controller!;
    for (var i = 0; i < 4 && !host.directoryViews.any((r) => r.$1 == 100 && r.$2?.descending == true); i++) {
      scroll.jumpTo(scroll.position.maxScrollExtent);
      await tester.pumpAndSettle();
    }
    expect(host.directoryViews.any((r) => r.$1 == 100 &&
        r.$2?.sort == MobileWorkspaceDirectorySort.size && r.$2?.descending == true), isTrue);
    expect(tester.takeException(), isNull);
    await _tap(tester, find.byTooltip('Sort and filter'));
    await _tap(tester, find.text('Reset view'));
    expect(host.directoryViews.last.$2, isNull);
    expect(find.byKey(const ValueKey('directory-view-summary')), findsNothing);
  });

  testWidgets('Inline workspace search traverses nested paginated entries and retains long press actions', (tester) async {
    final host = _batchHost()..batchEntries = [
      const MobileWorkspaceDirectoryEntry(name: 'src', relativePath: 'src', isDirectory: true, sizeBytes: 0),
      const MobileWorkspaceDirectoryEntry(name: 'nested', relativePath: 'src/nested', isDirectory: true, sizeBytes: 0),
      for (var i = 0; i < 105; i++)
        MobileWorkspaceDirectoryEntry(name: 'file$i.bin', relativePath: 'src/nested/file$i.bin',
            isDirectory: false, sizeBytes: i),
      const MobileWorkspaceDirectoryEntry(name: 'Target.PNG', relativePath: 'src/nested/Target.PNG',
          isDirectory: false, sizeBytes: 5),
    ];
    await _mount(tester, host, _browser);
    final field = find.byKey(const ValueKey('directory-inline-name-filter'));
    expect(find.byKey(const ValueKey('src/nested/Target.PNG')), findsNothing);
    await tester.enterText(field, 'tar');
    await tester.pump(const Duration(milliseconds: 60));
    await tester.enterText(field, 'target');
    await tester.pump(const Duration(milliseconds: 200));
    await tester.pumpAndSettle();
    expect(host.directories.map((r) => r.$1), containsAll(['', 'src', 'src/nested']));
    expect(host.directoryViews.every((r) => r.$2 == null), isTrue);
    expect(host.directoryViews.any((r) => r.$1 == 100), isTrue);
    final target = find.byKey(const ValueKey('src/nested/Target.PNG'));
    expect(target, findsOneWidget);
    expect(find.byKey(const ValueKey('src/nested/file0.bin')), findsNothing);
    await tester.longPress(target);
    await tester.pumpAndSettle();
    expect(find.text('Open file'), findsOneWidget);
    expect(find.text('Copy relative path'), findsOneWidget);
    expect(find.text('File details'), findsOneWidget);
    await _tap(tester, find.text('Rename file'));
    await tester.enterText(find.widgetWithText(TextFormField, 'New filename'), 'Target-renamed.PNG');
    await _tap(tester, find.widgetWithText(FilledButton, 'Review'));
    expect(find.text('src/nested/Target-renamed.PNG'), findsOneWidget);
    expect(host.regularRenames, isEmpty);
    await _tap(tester, find.widgetWithText(FilledButton, 'Rename'));
    expect(host.regularRenames.single.destination, 'src/nested/Target-renamed.PNG');
    expect(find.byKey(const ValueKey('src/nested/Target-renamed.PNG')), findsOneWidget);
    expect(host.fileReads, isEmpty);
    await _tap(tester, find.byTooltip('Clear filename filter'));
    expect(host.directoryViews.last.$2, isNull);
    expect(find.byKey(const ValueKey('src')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('Folder view filters unloaded names and types, handles invalid and empty filters', (tester) async {
    final host = _batchHost()..directoryViewSupported = true..batchEntries = [
      const MobileWorkspaceDirectoryEntry(name: 'assets', relativePath: 'assets', isDirectory: true, sizeBytes: 0),
      for (var i = 0; i < 105; i++)
        MobileWorkspaceDirectoryEntry(name: 'file$i.bin', relativePath: 'file$i.bin', isDirectory: false, sizeBytes: i),
      const MobileWorkspaceDirectoryEntry(name: 'Target.PNG', relativePath: 'Target.PNG', isDirectory: false, sizeBytes: 7),
    ];
    await _mount(tester, host, _browser);
    await _tap(tester, find.byTooltip('Sort and filter'));
    await _tap(tester, find.byKey(const ValueKey('directory-filter-kind')));
    await _tap(tester, find.text('Files').last);
    final extension = find.byKey(const ValueKey('directory-filter-extension'));
    await tester.ensureVisible(extension);
    await tester.enterText(extension, '.png');
    await tester.pumpAndSettle();
    final apply = find.widgetWithText(FilledButton, 'Apply');
    expect(tester.widget<FilledButton>(apply).onPressed, isNull);
    await tester.enterText(extension, 'PNG');
    final name = find.byKey(const ValueKey('directory-filter-name'));
    await tester.ensureVisible(name);
    await tester.enterText(name, 'target');
    await _tap(tester, apply);
    expect(host.directoryViews.last.$2?.kind, MobileWorkspaceDirectoryKind.files);
    expect(host.directoryViews.last.$2?.extension, 'PNG');
    expect(host.directoryViews.last.$2?.nameContains, 'target');
    expect(find.byKey(const ValueKey('Target.PNG')), findsOneWidget);
    expect(find.byKey(const ValueKey('assets')), findsNothing);
    expect(find.byKey(const ValueKey('file0.bin')), findsNothing);
    await _tap(tester, find.byTooltip('Sort and filter'));
    await tester.ensureVisible(name);
    await tester.enterText(name, 'not found');
    await _tap(tester, apply);
    expect(find.text('No items match the filter'), findsOneWidget);
    await _tap(tester, find.text('Clear filter'));
    expect(host.directoryViews.last.$2, isNull);
    expect(find.byKey(const ValueKey('assets')), findsOneWidget);
  });

  testWidgets('Folder view compact and grid work on a legacy Host and preserve item actions', (tester) async {
    final host = _batchHost();
    await _mount(tester, host, _browser);
    await _tap(tester, find.byTooltip('Sort and filter'));
    expect(find.textContaining('Update the paired Host'), findsOneWidget);
    expect(find.byKey(const ValueKey('directory-sort-mode')), findsNothing);
    await _tap(tester, find.byKey(const ValueKey('directory-display-mode')));
    await _tap(tester, find.text('Compact').last);
    await _tap(tester, find.widgetWithText(FilledButton, 'Apply'));
    expect(tester.widget<ListTile>(find.byKey(const ValueKey('file0.bin'))).dense, isTrue);
    expect(find.text('5 bytes'), findsNothing);
    await _tap(tester, find.byTooltip('Sort and filter'));
    await _tap(tester, find.byKey(const ValueKey('directory-display-mode')));
    await _tap(tester, find.text('Grid').last);
    await _tap(tester, find.widgetWithText(FilledButton, 'Apply'));
    expect(tester.widget(find.byKey(const ValueKey('assets'))), isA<Card>());
    expect(tester.getTopLeft(find.byKey(const ValueKey('assets'))).dy,
        tester.getTopLeft(find.byKey(const ValueKey('target'))).dy);
    expect(host.directoryViews.every((r) => r.$2 == null), isTrue);
    await _tap(tester, find.byTooltip('Actions for assets'));
    expect(find.text('Rename folder'), findsOneWidget);
    await tester.tapAt(const Offset(4, 4));
    await tester.pumpAndSettle();
    await _tap(tester, find.byTooltip('Select items'));
    await _tap(tester, find.byKey(const ValueKey('assets')));
    expect(find.text('1 selected'), findsOneWidget);
    await _edge(tester);
    expect(tester.widget(find.byKey(const ValueKey('assets'))), isA<Card>());
    await _tap(tester, find.byKey(const ValueKey('target')));
    expect(host.directories.last, ('target', false));
    expect(tester.takeException(), isNull);
  });

  testWidgets('Folder view discards an option dialog opened on a replaced Host', (tester) async {
    final host = _batchHost()..directoryViewSupported = true;
    final replacement = _batchHost();
    final connection = ValueNotifier(host);
    addTearDown(connection.dispose);
    await _mount(tester, host, _browser, connection: connection);
    await _tap(tester, find.byTooltip('Sort and filter'));
    await _tap(tester, find.byKey(const ValueKey('directory-sort-mode')));
    await _tap(tester, find.text('Modified').last);
    final container = ProviderScope.containerOf(tester.element(find.byType(WorkspaceDirectoryBrowserScreen)));
    connection.value = replacement;
    container.invalidate(hostConnectionControllerProvider('host'));
    await tester.pumpAndSettle();
    await _tap(tester, find.widgetWithText(FilledButton, 'Apply'));
    expect(replacement.directoryViews, isNotEmpty);
    expect(replacement.directoryViews.every((r) => r.$2 == null), isTrue);
    expect(host.directoryViews.every((r) => r.$2 == null), isTrue);
  });

  testWidgets('Folder places persist favorites and last verified folder across closing and reopening', (tester) async {
    final host = _batchHost()..batchEntries = [
      const MobileWorkspaceDirectoryEntry(name: 'assets', relativePath: 'assets', isDirectory: true, sizeBytes: 0),
      const MobileWorkspaceDirectoryEntry(name: 'deep', relativePath: 'assets/deep', isDirectory: true, sizeBytes: 0),
      const MobileWorkspaceDirectoryEntry(name: 'target', relativePath: 'target', isDirectory: true, sizeBytes: 0),
      const MobileWorkspaceDirectoryEntry(name: 'notes.md', relativePath: 'assets/deep/notes.md', isDirectory: false, sizeBytes: 5),
    ];
    final nav = await _mount(tester, host, _browser);
    await _tap(tester, find.byKey(const ValueKey('assets')));
    await _tap(tester, find.byTooltip('Add current folder to favorites'));
    expect(find.byTooltip('Remove current folder from favorites'), findsOneWidget);
    await _tap(tester, find.byKey(const ValueKey('assets/deep')));
    await _tap(tester, find.byTooltip('Add current folder to favorites'));
    await _tap(tester, find.byTooltip('Folder actions'));
    await _tap(tester, find.text('Close file browser'));
    expect(find.text('Home'), findsOneWidget);
    expect(find.byType(WorkspaceDirectoryBrowserScreen), findsNothing);
    unawaited(nav.currentState!.push<void>(MaterialPageRoute(builder: (_) => _browser)));
    await tester.pumpAndSettle();
    expect(host.directories.last, ('assets/deep', false));
    expect(find.byKey(const ValueKey('assets/deep/notes.md')), findsOneWidget);
    expect(find.byTooltip('Remove current folder from favorites'), findsOneWidget);
    await _tap(tester, find.byTooltip('Folder places'));
    expect(find.text('Favorites (2/20)'), findsOneWidget);
    expect(find.byKey(const ValueKey('directory-favorite:assets')), findsOneWidget);
    expect(find.byKey(const ValueKey('directory-recent:assets/deep')), findsOneWidget);
    await _tap(tester, find.byKey(const ValueKey('directory-favorite:assets')));
    expect(host.directories.last, ('assets', false));
    expect(find.byKey(const ValueKey('assets/deep')), findsOneWidget);
    await _tap(tester, find.byTooltip('Folder places'));
    await _tap(tester, find.byTooltip('Remove favorite assets/deep'));
    expect(find.text('Favorites (1/20)'), findsOneWidget);
    expect(find.byKey(const ValueKey('directory-favorite:assets/deep')), findsNothing);
    await _tap(tester, find.text('Clear recent'));
    expect(find.text('Verified folders appear here after you open them.'), findsOneWidget);
    expect(find.byKey(const ValueKey('directory-favorite:assets')), findsOneWidget);
    await _tap(tester, find.byKey(const ValueKey('directory-place-root')));
    expect(host.directories.last, ('', false));
    expect(find.byKey(const ValueKey('target')), findsOneWidget);
    final places = await LocalWorkspaceDirectoryPlacesRepository(hostId: 'host', workspaceId: 'workspace').load();
    expect(places.favorites, ['assets']);
    expect(places.recent, isEmpty);
    expect(places.lastDirectory, '');
  });

  testWidgets('Folder places verifies missing saved folder and preserves favorite for manual removal', (tester) async {
    final repository = LocalWorkspaceDirectoryPlacesRepository(hostId: 'host', workspaceId: 'workspace');
    await repository.update((places) => places.visit('missing').toggleFavorite('missing'));
    final host = _batchHost()..unavailableDirectoryPaths.add('missing');
    await _mount(tester, host, _browser);
    expect(host.directories, [('missing', false), ('', false)]);
    expect(find.text('Saved folder unavailable. Opened workspace root.'), findsOneWidget);
    expect(find.byKey(const ValueKey('assets')), findsOneWidget);
    await _tap(tester, find.byTooltip('Folder places'));
    expect(find.byKey(const ValueKey('directory-favorite:missing')), findsOneWidget);
    await _tap(tester, find.byTooltip('Remove favorite missing'));
    expect(find.text('Favorites (0/20)'), findsOneWidget);
    await _tap(tester, find.byTooltip('Close folder places'));
    final places = await repository.load();
    expect(places.lastDirectory, '');
    expect(places.favorites, isEmpty);
  });

  testWidgets('Folder places opened on old connection cannot navigate a replacement Host', (tester) async {
    final repository = LocalWorkspaceDirectoryPlacesRepository(hostId: 'host', workspaceId: 'workspace');
    await repository.update((places) => places.toggleFavorite('assets'));
    final host = _batchHost();
    final replacement = _batchHost();
    final connection = ValueNotifier(host);
    addTearDown(connection.dispose);
    await _mount(tester, host, _browser, connection: connection);
    await _tap(tester, find.byTooltip('Folder places'));
    final container = ProviderScope.containerOf(tester.element(find.byType(WorkspaceDirectoryBrowserScreen)));
    connection.value = replacement;
    container.invalidate(hostConnectionControllerProvider('host'));
    await tester.pumpAndSettle();
    await _tap(tester, find.byKey(const ValueKey('directory-favorite:assets')));
    expect(host.directories.where((r) => r.$1 == 'assets'), isEmpty);
    expect(replacement.directories.where((r) => r.$1 == 'assets'), isEmpty);
    expect(replacement.directories, [('', false)]);
    expect(find.byKey(const ValueKey('assets')), findsOneWidget);
  });

  testWidgets('Recovery batch mixes native folders, binary files and legacy text, then restores after confirmation', (tester) async {
    final folder = _recoveryItem(1, 'assets', folder: true, copied: true);
    final binary = _recoveryItem(2, 'photo.png');
    final text = _recoveryItem(2, 'notes.md', native: false, timestamp: 9997);
    final host = _Host()
      ..nativeRecoverySupported = true
      ..crossVolumeRecoverySupported = true
      ..nativeItems.addAll([folder, binary])
      ..textTrashItems.add(text);
    await _mount(tester, host, _recovery);
    await _selectRecovery(tester, [folder, binary, text]);
    expect(find.text('3 selected'), findsOneWidget);
    final restore = find.byKey(const ValueKey('recovery-batch-restore'));
    await _tap(tester, restore);
    expect(find.text('Restore 3 items?'), findsOneWidget);
    expect(find.text('/assets'), findsOneWidget);
    expect(find.text('/photo.png'), findsOneWidget);
    expect(find.text('/notes.md'), findsOneWidget);
    expect(find.textContaining('Cross-volume restoration verifies'), findsOneWidget);
    await _tap(tester, find.text('Cancel'));
    expect(host.restoreOrder, isEmpty);
    expect(find.text('3 selected'), findsOneWidget);
    await _tap(tester, restore);
    await _tap(tester, find.widgetWithText(FilledButton, 'Restore'));
    expect(find.text('3 of 3 restored'), findsOneWidget);
    expect(host.restoreOrder, [('native', folder.id), ('native', binary.id), ('text', text.id)]);
    expect(host.crossVolumeRestoreConsents, [true, true]);
    expect(host.nativeTrashLists, greaterThanOrEqualTo(3));
    expect(host.textTrashLists, greaterThanOrEqualTo(3));
    expect(host.fileReads, isEmpty);
    await _tap(tester, find.text('Done'));
    expect(find.text('No recoverable files'), findsOneWidget);
    expect(restore, findsNothing);
  });

  testWidgets('Recovery batch blocks overlapping paths and old Host copied records', (tester) async {
    final folder = _recoveryItem(1, 'assets', folder: true);
    final child = _recoveryItem(2, 'assets/photo.png');
    final same = _recoveryItem(3, 'ASSETS', native: false);
    final copy = _recoveryItem(4, 'copied.bin', copied: true);
    final other = _recoveryItem(5, 'notes.md', native: false);
    final host = _Host()
      ..nativeRecoverySupported = true
      ..nativeItems.addAll([folder, child, copy])
      ..textTrashItems.addAll([same, other]);
    await _mount(tester, host, _recovery);
    await _selectRecovery(tester, [folder]);
    await _tap(tester, _recoveryRow(child));
    await _tap(tester, _recoveryRow(same));
    expect(find.text('1 selected'), findsOneWidget);
    expect(find.text('Select only one backup for each path. Restore overlapping folders and files separately.'), findsOneWidget);
    final checkbox = find.descendant(of: _recoveryRow(copy), matching: find.byType(Checkbox));
    await tester.ensureVisible(checkbox);
    expect(tester.widget<Checkbox>(checkbox).onChanged, isNull);
    await _tap(tester, find.byTooltip('Select restorable items'));
    expect(find.text('2 selected'), findsOneWidget);
    await _tap(tester, find.byKey(const ValueKey('recovery-batch-restore')));
    expect(find.text('/assets'), findsOneWidget);
    expect(find.text('/notes.md'), findsOneWidget);
    expect(find.text('/assets/photo.png'), findsNothing);
    await _tap(tester, find.text('Cancel'));
    await _edge(tester);
    expect(find.text('Recoverable files'), findsOneWidget);
    expect(host.restoreOrder, isEmpty);
  });

  testWidgets('Recovery batch revalidates all metadata before sending any mutation', (tester) async {
    final first = _recoveryItem(1, 'assets', folder: true);
    final second = _recoveryItem(2, 'notes.md', native: false);
    final host = _Host()..nativeRecoverySupported = true
      ..nativeItems.add(first)..textTrashItems.add(second);
    await _mount(tester, host, _recovery);
    await _selectRecovery(tester, [first, second]);
    await _tap(tester, find.byKey(const ValueKey('recovery-batch-restore')));
    expect(find.text('Restore 2 items?'), findsOneWidget);
    host.textTrashItems[0] = _recoveryItem(2, 'notes.md', native: false, sha: 'b' * 64);
    await _tap(tester, find.widgetWithText(FilledButton, 'Restore'));
    expect(host.restoreOrder, isEmpty);
    expect(find.text('Recovery list changed. No items restored. Review the refreshed list.'), findsOneWidget);
    expect(find.text('Restore results'), findsNothing);
    expect(find.text('Recoverable files'), findsOneWidget);
  });

  testWidgets('Recovery batch reports a blocked item and leaves the rest unattempted', (tester) async {
    final first = _recoveryItem(1, 'assets', folder: true);
    final blocked = _recoveryItem(2, 'occupied.md', native: false);
    final last = _recoveryItem(3, 'photo.png');
    final host = _Host()..nativeRecoverySupported = true
      ..nativeItems.addAll([first, last])..textTrashItems.add(blocked)
      ..blockedTextRestoreIds.add(blocked.id);
    await _mount(tester, host, _recovery);
    await _selectRecovery(tester, [first, blocked, last]);
    await _tap(tester, find.byKey(const ValueKey('recovery-batch-restore')));
    await _tap(tester, find.widgetWithText(FilledButton, 'Restore'));
    expect(host.restoreOrder, [('native', first.id), ('text', blocked.id)]);
    expect(find.text('1 of 3 restored'), findsOneWidget);
    expect(find.text('Blocked'), findsOneWidget);
    expect(find.text('Not attempted'), findsOneWidget);
    expect(find.text('1 not attempted'), findsOneWidget);
    await _tap(tester, find.text('Done'));
    expect(_recoveryRow(first), findsNothing);
    expect(_recoveryRow(blocked), findsOneWidget);
    expect(_recoveryRow(last), findsOneWidget);
  });

  testWidgets('Recovery batch never retries an uncertain native receipt', (tester) async {
    final first = _recoveryItem(1, 'photo.png');
    final last = _recoveryItem(2, 'notes.md', native: false);
    final host = _Host()..nativeRecoverySupported = true
      ..nativeItems.add(first)..textTrashItems.add(last)
      ..wrongNativeRestoreIds.add(first.id);
    await _mount(tester, host, _recovery);
    await _selectRecovery(tester, [first, last]);
    await _tap(tester, find.byKey(const ValueKey('recovery-batch-restore')));
    await _tap(tester, find.widgetWithText(FilledButton, 'Restore'));
    expect(host.restoreOrder, [('native', first.id)]);
    expect(find.text('0 of 2 restored'), findsOneWidget);
    expect(find.text('Not confirmed'), findsOneWidget);
    expect(find.text('Not attempted'), findsOneWidget);
    await _tap(tester, find.text('Done'));
    expect(_recoveryRow(first), findsOneWidget);
    expect(_recoveryRow(last), findsOneWidget);
  });

  testWidgets('Recovery batch selection respects 50-item limit and text-only Host', (tester) async {
    final host = _Host()..textTrashItems.addAll([
      for (var i = 1; i <= 55; i++) _recoveryItem(i, 'note$i.md', native: false),
    ]);
    await _mount(tester, host, _recovery);
    await _tap(tester, find.byTooltip('Select recovery items'));
    await _tap(tester, find.byTooltip('Select restorable items'));
    expect(find.text('50 selected'), findsOneWidget);
    await _tap(tester, find.byTooltip('Select restorable items'));
    expect(find.text('0 selected'), findsOneWidget);
    expect(tester.widget<FilledButton>(find.byKey(const ValueKey('recovery-batch-restore'))).onPressed, isNull);
    await _tap(tester, find.byTooltip('Select restorable items'));
    await _edge(tester);
    expect(find.text('Recoverable files'), findsOneWidget);
    expect(find.byKey(const ValueKey('recovery-selection-count')), findsNothing);
    expect(host.restoreOrder, isEmpty);
    expect(host.nativeTrashLists, 0);
  });

  testWidgets('Recovery batch uses healthy text store after native list failure', (tester) async {
    final text = _recoveryItem(1, 'notes.md', native: false);
    final host = _Host()..nativeRecoverySupported = true
      ..nativeTrashListFailed = true..textTrashItems.add(text);
    await _mount(tester, host, _recovery);
    expect(find.text('Unable to list native recovery items.'), findsOneWidget);
    await _selectRecovery(tester, [text]);
    await _tap(tester, find.byKey(const ValueKey('recovery-batch-restore')));
    await _tap(tester, find.widgetWithText(FilledButton, 'Restore'));
    expect(host.restoreOrder, [('text', text.id)]);
    expect(find.text('1 of 1 restored'), findsOneWidget);
    await _tap(tester, find.text('Done'));
    expect(find.text('Unable to list native recovery items.'), findsOneWidget);
  });

  testWidgets('Recovery batch confirmation cannot restore on a replacement Host', (tester) async {
    final item = _recoveryItem(1, 'assets', folder: true);
    final host = _Host()..nativeRecoverySupported = true..nativeItems.add(item);
    final replacement = _Host()..nativeRecoverySupported = true..nativeItems.add(item);
    final connection = ValueNotifier(host);
    addTearDown(connection.dispose);
    await _mount(tester, host, _recovery, connection: connection);
    await _selectRecovery(tester, [item]);
    await _tap(tester, find.byKey(const ValueKey('recovery-batch-restore')));
    final container = ProviderScope.containerOf(tester.element(find.byType(WorkspaceTrashScreen)));
    connection.value = replacement;
    container.invalidate(hostConnectionControllerProvider('host'));
    await tester.pumpAndSettle();
    await _tap(tester, find.widgetWithText(FilledButton, 'Restore'));
    expect(host.restoreOrder, isEmpty);
    expect(replacement.restoreOrder, isEmpty);
    expect(find.text('Recoverable files'), findsOneWidget);
  });

  testWidgets('Recovery batch stops after connection changes during a confirmed item', (tester) async {
    final first = _recoveryItem(1, 'assets', folder: true);
    final last = _recoveryItem(2, 'notes.md', native: false);
    final host = _Host()..nativeRecoverySupported = true
      ..nativeItems.add(first)..textTrashItems.add(last)
      ..nativeRestoreGate = Completer<void>();
    final replacement = _Host()..nativeRecoverySupported = true..textTrashItems.add(last);
    final connection = ValueNotifier(host);
    addTearDown(connection.dispose);
    await _mount(tester, host, _recovery, connection: connection);
    await _selectRecovery(tester, [first, last]);
    await _tap(tester, find.byKey(const ValueKey('recovery-batch-restore')));
    await tester.tap(find.widgetWithText(FilledButton, 'Restore'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(host.nativeRestores, [first.id]);
    final container = ProviderScope.containerOf(tester.element(find.byType(WorkspaceTrashScreen)));
    connection.value = replacement;
    container.invalidate(hostConnectionControllerProvider('host'));
    await tester.pump();
    host.nativeRestoreGate!.complete();
    await tester.pumpAndSettle();
    expect(host.restoreOrder, [('native', first.id)]);
    expect(replacement.restoreOrder, isEmpty);
    expect(find.text('1 of 2 restored'), findsOneWidget);
    expect(find.text('Not attempted'), findsOneWidget);
    await _tap(tester, find.text('Done'));
    expect(_recoveryRow(last), findsOneWidget);
  });

  testWidgets('Explorer batch rename previews mixed prefix and suffix, preserves extensions, confirms once', (tester) async {
    final host = _batchHost();
    await _mount(tester, host, _browser);
    await _selectExplorerBatch(tester, ['assets', 'file0.bin', 'file1.bin']);
    final rename = find.byKey(const ValueKey('directory-batch-rename'));
    await _tap(tester, rename);
    final review = find.widgetWithText(FilledButton, 'Review');
    expect(find.text('Batch rename'), findsOneWidget);
    expect(tester.widget<FilledButton>(review).onPressed, isNull);
    await tester.enterText(find.byKey(const ValueKey('batch-rename-prefix')), 'new-');
    await tester.enterText(find.byKey(const ValueKey('batch-rename-suffix')), '-v2');
    await tester.pumpAndSettle();
    expect(find.text('→ new-assets-v2'), findsOneWidget);
    expect(find.text('→ new-file0-v2.bin'), findsOneWidget);
    expect(find.text('→ new-file1-v2.bin'), findsOneWidget);
    expect(host.regularRenameReviews, isEmpty);
    await _tap(tester, review);
    expect(find.text('Rename 3 items?'), findsOneWidget);
    expect(find.text('To: /new-file0-v2.bin'), findsOneWidget);
    expect(host.folderRelocations, isEmpty);
    expect(host.regularRenames, isEmpty);
    await _tap(tester, find.text('Cancel'));
    expect(find.text('3 selected'), findsOneWidget);
    expect(host.regularRenames, isEmpty);
    await _tap(tester, rename);
    await tester.enterText(find.byKey(const ValueKey('batch-rename-prefix')), 'new-');
    await _tap(tester, review);
    await _tap(tester, find.widgetWithText(FilledButton, 'Rename'));
    expect(find.text('3 of 3 confirmed'), findsOneWidget);
    expect(host.folderRelocations.single.destination, 'new-assets');
    expect(host.regularRenames.map((r) => r.destination), ['new-file0.bin', 'new-file1.bin']);
    expect(host.fileReads, isEmpty);
    await _tap(tester, find.text('Done'));
    expect(find.byKey(const ValueKey('new-assets')), findsOneWidget);
    expect(find.byKey(const ValueKey('new-file0.bin')), findsOneWidget);
    expect(find.byKey(const ValueKey('file0.bin')), findsNothing);
  });

  testWidgets('Explorer batch rename numbering follows preview order and checks numeric limits', (tester) async {
    final host = _batchHost();
    await _mount(tester, host, _browser);
    await _selectExplorerBatch(tester, ['file1.bin', 'assets', 'file0.bin']);
    await _tap(tester, find.byKey(const ValueKey('directory-batch-rename')));
    await _tap(tester, find.byKey(const ValueKey('batch-rename-mode')));
    await _tap(tester, find.text('Numbering').last);
    await tester.enterText(find.byKey(const ValueKey('batch-rename-start')), '999999');
    await tester.pumpAndSettle();
    final review = find.widgetWithText(FilledButton, 'Review');
    expect(tester.widget<FilledButton>(review).onPressed, isNull);
    await tester.enterText(find.byKey(const ValueKey('batch-rename-start')), '7');
    await tester.enterText(find.byKey(const ValueKey('batch-rename-digits')), '3');
    await tester.pumpAndSettle();
    expect(find.text('→ 007_assets'), findsOneWidget);
    expect(find.text('→ 008_file0.bin'), findsOneWidget);
    expect(find.text('→ 009_file1.bin'), findsOneWidget);
    await _tap(tester, review);
    await _tap(tester, find.widgetWithText(FilledButton, 'Rename'));
    expect(find.text('3 of 3 confirmed'), findsOneWidget);
    expect(host.folderRelocations.single.destination, '007_assets');
    expect(host.regularRenames.map((r) => r.destination), ['008_file0.bin', '009_file1.bin']);
    await _tap(tester, find.text('Done'));
  });

  testWidgets('Explorer batch rename literal replacement skips unchanged items and can include extensions', (tester) async {
    final host = _batchHost();
    await _mount(tester, host, _browser);
    await _selectExplorerBatch(tester, ['assets', 'file0.bin', 'file1.bin']);
    await _tap(tester, find.byKey(const ValueKey('directory-batch-rename')));
    await _tap(tester, find.byKey(const ValueKey('batch-rename-mode')));
    await _tap(tester, find.text('Replace text').last);
    final review = find.widgetWithText(FilledButton, 'Review');
    await tester.enterText(find.byKey(const ValueKey('batch-rename-find')), '.bin');
    await tester.enterText(find.byKey(const ValueKey('batch-rename-replace')), r'.bak$1');
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(review).onPressed, isNull);
    await _tap(tester, find.byKey(const ValueKey('batch-rename-extension')));
    expect(find.text(r'→ file0.bak$1'), findsOneWidget);
    expect(find.text(r'→ file1.bak$1'), findsOneWidget);
    expect(find.text('2 to rename · 1 unchanged · 0 conflicts'), findsOneWidget);
    await _tap(tester, review);
    expect(find.text('Rename 2 items?'), findsOneWidget);
    expect(host.folderSelections, isEmpty);
    await _tap(tester, find.widgetWithText(FilledButton, 'Rename'));
    expect(find.text('2 of 2 confirmed'), findsOneWidget);
    expect(host.regularRenames.map((r) => r.destination), [r'file0.bak$1', r'file1.bak$1']);
    await _tap(tester, find.text('Done'));
    expect(find.byKey(const ValueKey('assets')), findsOneWidget);
  });

  testWidgets('Explorer batch rename blocks collisions, duplicate targets, case-only and invalid names', (tester) async {
    final host = _batchHost();
    await _mount(tester, host, _browser);
    await _selectExplorerBatch(tester, ['file0.bin', 'file1.bin']);
    await _tap(tester, find.byKey(const ValueKey('directory-batch-rename')));
    final review = find.widgetWithText(FilledButton, 'Review');
    await tester.enterText(find.byKey(const ValueKey('batch-rename-prefix')), '../');
    await tester.pumpAndSettle();
    expect(find.text('Invalid or too long filename.'), findsNWidgets(2));
    expect(tester.widget<FilledButton>(review).onPressed, isNull);
    await _tap(tester, find.byKey(const ValueKey('batch-rename-mode')));
    await _tap(tester, find.text('Replace text').last);
    final search = find.byKey(const ValueKey('batch-rename-find'));
    final replace = find.byKey(const ValueKey('batch-rename-replace'));
    await tester.enterText(search, 'file0');
    await tester.enterText(replace, 'file1');
    await tester.pumpAndSettle();
    expect(find.text('Name already exists.'), findsOneWidget);
    expect(tester.widget<FilledButton>(review).onPressed, isNull);
    await tester.enterText(replace, 'FILE0');
    await tester.pumpAndSettle();
    expect(find.text('Case-only rename is not supported.'), findsOneWidget);
    expect(tester.widget<FilledButton>(review).onPressed, isNull);
    await _tap(tester, find.text('Cancel'));
    expect(host.regularRenameReviews, isEmpty);
    expect(host.regularRenames, isEmpty);
  });

  testWidgets('Explorer batch rename rejects convergent targets and supports case-insensitive literal replacement', (tester) async {
    final host = _batchHost()..batchEntries = [
      const MobileWorkspaceDirectoryEntry(name: 'Photo0.bin', relativePath: 'Photo0.bin', isDirectory: false, sizeBytes: 5),
      const MobileWorkspaceDirectoryEntry(name: 'Photo00.bin', relativePath: 'Photo00.bin', isDirectory: false, sizeBytes: 5),
    ];
    await _mount(tester, host, _browser);
    await _selectExplorerBatch(tester, ['Photo0.bin', 'Photo00.bin']);
    await _tap(tester, find.byKey(const ValueKey('directory-batch-rename')));
    await _tap(tester, find.byKey(const ValueKey('batch-rename-mode')));
    await _tap(tester, find.text('Replace text').last);
    final search = find.byKey(const ValueKey('batch-rename-find'));
    final replacement = find.byKey(const ValueKey('batch-rename-replace'));
    final review = find.widgetWithText(FilledButton, 'Review');
    await tester.enterText(search, '0');
    await tester.pumpAndSettle();
    expect(find.text('Duplicate destination.'), findsNWidgets(2));
    expect(tester.widget<FilledButton>(review).onPressed, isNull);
    await tester.enterText(search, 'photo');
    await tester.enterText(replacement, 'image');
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(review).onPressed, isNull);
    await _tap(tester, find.widgetWithText(CheckboxListTile, 'Ignore case'));
    expect(find.text('→ image0.bin'), findsOneWidget);
    expect(find.text('→ image00.bin'), findsOneWidget);
    await _tap(tester, review);
    await _tap(tester, find.widgetWithText(FilledButton, 'Rename'));
    expect(find.text('2 of 2 confirmed'), findsOneWidget);
    expect(host.regularRenames.map((r) => r.destination), ['image0.bin', 'image00.bin']);
    await _tap(tester, find.text('Done'));
  });

  testWidgets('Explorer batch rename reviews every target before writes and stops on uncertain receipt', (tester) async {
    final host = _batchHost()..badRegularRenameReview = true;
    await _mount(tester, host, _browser);
    await _selectExplorerBatch(tester, ['assets', 'file0.bin', 'file1.bin']);
    final rename = find.byKey(const ValueKey('directory-batch-rename'));
    Future<void> enterRule() async {
      await _tap(tester, rename);
      await tester.enterText(find.byKey(const ValueKey('batch-rename-prefix')), 'x-');
      await _tap(tester, find.widgetWithText(FilledButton, 'Review'));
    }
    await enterRule();
    expect(find.text('Batch review failed. No items were changed. Check the source and destination.'), findsOneWidget);
    expect(host.folderReviews, hasLength(1));
    expect(host.folderRelocations, isEmpty);
    expect(host.regularRenames, isEmpty);
    host.badRegularRenameReview = false;
    host.badRegularRenameReceipt = true;
    await enterRule();
    expect(find.text('Rename 3 items?'), findsOneWidget);
    await _tap(tester, find.widgetWithText(FilledButton, 'Rename'));
    expect(host.folderRelocations, hasLength(1));
    expect(host.regularRenames.single.relativePath, 'file0.bin');
    expect(find.text('1 of 3 confirmed'), findsOneWidget);
    expect(find.text('Not confirmed'), findsOneWidget);
    expect(find.text('Not attempted'), findsOneWidget);
    await _tap(tester, find.text('Done'));
    expect(find.byKey(const ValueKey('x-assets')), findsOneWidget);
    expect(find.byKey(const ValueKey('file1.bin')), findsOneWidget);
  });

  testWidgets('Explorer batch rename confirmation cannot affect replacement Host', (tester) async {
    final host = _batchHost();
    final replacement = _batchHost();
    final connection = ValueNotifier(host);
    addTearDown(connection.dispose);
    await _mount(tester, host, _browser, connection: connection);
    await _selectExplorerBatch(tester, ['assets', 'file0.bin']);
    await _tap(tester, find.byKey(const ValueKey('directory-batch-rename')));
    await tester.enterText(find.byKey(const ValueKey('batch-rename-prefix')), 'new-');
    await _tap(tester, find.widgetWithText(FilledButton, 'Review'));
    expect(find.text('Rename 2 items?'), findsOneWidget);
    final container = ProviderScope.containerOf(tester.element(find.byType(WorkspaceDirectoryBrowserScreen)));
    connection.value = replacement;
    container.invalidate(hostConnectionControllerProvider('host'));
    await tester.pumpAndSettle();
    await _tap(tester, find.widgetWithText(FilledButton, 'Rename'));
    expect(host.folderRelocations, isEmpty);
    expect(host.regularRenames, isEmpty);
    expect(replacement.folderRelocations, isEmpty);
    expect(replacement.regularRenames, isEmpty);
    expect(find.text('Rename results'), findsNothing);
  });

  testWidgets('Explorer batch copy reviews mixed items, cancels, and copies independently', (tester) async {
    final host = _batchHost();
    await _mount(tester, host, _browser);
    await _selectExplorerBatch(tester, ['assets', 'file0.bin', 'file1.bin']);
    expect(find.text('3 selected'), findsOneWidget);
    await _tap(tester, find.byKey(const ValueKey('directory-batch-copy')));
    expect(host.folderCopySelections, ['assets']);
    expect(host.regularCopySelections, ['file0.bin', 'file1.bin']);
    expect(find.text('Copied: 3 items'), findsOneWidget);
    expect(host.folderCopies, isEmpty);
    expect(host.regularCopies, isEmpty);
    await _tap(tester, find.byKey(const ValueKey('assets')));
    final paste = find.widgetWithText(FilledButton, 'Paste here');
    expect(tester.widget<FilledButton>(paste).onPressed, isNull);
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, find.byKey(const ValueKey('target')));
    await _tap(tester, paste);
    expect(find.text('Copy 3 items?'), findsOneWidget);
    expect(find.text('To: /target/assets'), findsOneWidget);
    expect(find.text('To: /target/file0.bin'), findsOneWidget);
    expect(find.text('To: /target/file1.bin'), findsOneWidget);
    await _tap(tester, find.text('Cancel'));
    expect(host.folderCopies, isEmpty);
    expect(host.regularCopies, isEmpty);
    expect(find.text('Copied: 3 items'), findsOneWidget);
    await _tap(tester, paste);
    await _tap(tester, find.widgetWithText(FilledButton, 'Copy'));
    expect(find.text('3 of 3 confirmed'), findsOneWidget);
    expect(host.folderCopies.single.destination, 'target/assets');
    expect(host.regularCopies.map((r) => r.destination), ['target/file0.bin', 'target/file1.bin']);
    expect(host.fileReads, isEmpty);
    await _tap(tester, find.text('Done'));
    expect(find.byKey(const ValueKey('target/assets')), findsOneWidget);
    expect(find.byKey(const ValueKey('target/file0.bin')), findsOneWidget);
    expect(paste, findsNothing);
    await _tap(tester, find.byTooltip('Parent folder'));
    expect(find.byKey(const ValueKey('assets')), findsOneWidget);
    expect(find.byKey(const ValueKey('file0.bin')), findsOneWidget);
  });

  testWidgets('Explorer batch review fails before writes and partial receipt stops remaining copies', (tester) async {
    final host = _batchHost()..rejectRegularCopyReview = true;
    await _mount(tester, host, _browser);
    await _selectExplorerBatch(tester, ['assets', 'file0.bin', 'file1.bin']);
    await _tap(tester, find.byKey(const ValueKey('directory-batch-copy')));
    final paste = find.widgetWithText(FilledButton, 'Paste here');
    await _tap(tester, find.byKey(const ValueKey('target')));
    await _tap(tester, paste);
    expect(host.folderCopyReviews, hasLength(1));
    expect(host.folderCopies, isEmpty);
    expect(host.regularCopies, isEmpty);
    expect(find.text('Batch review failed. No items were changed. Check the source and destination.'), findsOneWidget);
    host.rejectRegularCopyReview = false;
    host.badRegularCopyReceipt = true;
    await _tap(tester, paste);
    expect(find.text('Copy 3 items?'), findsOneWidget);
    await _tap(tester, find.widgetWithText(FilledButton, 'Copy'));
    expect(host.folderCopies, hasLength(1));
    expect(host.regularCopies.map((r) => r.relativePath), ['file0.bin']);
    expect(find.text('1 of 3 confirmed'), findsOneWidget);
    expect(find.text('Not confirmed'), findsOneWidget);
    expect(find.text('Not attempted'), findsOneWidget);
    expect(find.text('1 not attempted'), findsOneWidget);
    await _tap(tester, find.text('Done'));
    expect(paste, findsNothing);
    expect(find.byKey(const ValueKey('target/assets')), findsOneWidget);
    expect(host.fileReads, isEmpty);
  });

  testWidgets('Explorer batch same-folder copies suggest distinct portable sibling names', (tester) async {
    final host = _batchHost()
      ..copies['file0 copy.bin'] = 'existing'
      ..copies['file1 copy.bin'] = 'existing';
    await _mount(tester, host, _browser);
    await _selectExplorerBatch(tester, ['assets', 'file0.bin', 'file1.bin']);
    await _tap(tester, find.byKey(const ValueKey('directory-batch-copy')));
    await _tap(tester, find.widgetWithText(FilledButton, 'Paste here'));
    expect(find.text('Copy 3 items?'), findsOneWidget);
    expect(find.text('To: /assets copy'), findsOneWidget);
    expect(find.text('To: /file0 copy 2.bin'), findsOneWidget);
    expect(find.text('To: /file1 copy 2.bin'), findsOneWidget);
    await _tap(tester, find.widgetWithText(FilledButton, 'Copy'));
    expect(find.text('3 of 3 confirmed'), findsOneWidget);
    expect(host.folderCopies.single.destination, 'assets copy');
    expect(host.regularCopies.map((r) => r.destination), ['file0 copy 2.bin', 'file1 copy 2.bin']);
    expect(host.copies['file0 copy.bin'], 'existing');
    expect(host.copies['file1 copy.bin'], 'existing');
    await _tap(tester, find.text('Done'));
    expect(find.byKey(const ValueKey('assets')), findsOneWidget);
  });

  testWidgets('Explorer batch move forbids original folder and moves exact names', (tester) async {
    final host = _batchHost();
    await _mount(tester, host, _browser);
    await _selectExplorerBatch(tester, ['assets', 'file0.bin']);
    await _tap(tester, find.byKey(const ValueKey('directory-batch-move')));
    expect(find.text('Cut: 2 items'), findsOneWidget);
    final paste = find.widgetWithText(FilledButton, 'Paste here');
    expect(tester.widget<FilledButton>(paste).onPressed, isNull);
    await _tap(tester, find.byKey(const ValueKey('assets')));
    expect(tester.widget<FilledButton>(paste).onPressed, isNull);
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, find.byKey(const ValueKey('target')));
    await _tap(tester, paste);
    expect(find.text('Move 2 items?'), findsOneWidget);
    expect(find.text('To: /target/assets'), findsOneWidget);
    expect(find.text('To: /target/file0.bin'), findsOneWidget);
    await _tap(tester, find.widgetWithText(FilledButton, 'Move'));
    expect(find.text('2 of 2 confirmed'), findsOneWidget);
    expect(host.folderRelocations.single.destination, 'target/assets');
    expect(host.regularMoves.single.destination, 'target/file0.bin');
    expect(host.fileReads, isEmpty);
    await _tap(tester, find.text('Done'));
    await _tap(tester, find.byTooltip('Parent folder'));
    expect(find.byKey(const ValueKey('assets')), findsNothing);
    expect(find.byKey(const ValueKey('file0.bin')), findsNothing);
    expect(find.byKey(const ValueKey('file1.bin')), findsOneWidget);
  });

  testWidgets('Explorer batch recovery requires full confirmation and sends cross-volume consent', (tester) async {
    final host = _batchHost()..crossVolumeRecoverySupported = true;
    await _mount(tester, host, _browser);
    await _selectExplorerBatch(tester, ['assets', 'file0.bin']);
    final recover = find.byKey(const ValueKey('directory-batch-recovery'));
    await _tap(tester, recover);
    expect(find.text('Move to recovery 2 items?'), findsOneWidget);
    expect(find.text('/assets'), findsOneWidget);
    expect(find.text('/file0.bin'), findsOneWidget);
    await _tap(tester, find.text('Cancel'));
    expect(host.nativeMoves, isEmpty);
    expect(find.text('2 selected'), findsOneWidget);
    await _tap(tester, recover);
    await _tap(tester, find.widgetWithText(FilledButton, 'Move to recovery'));
    expect(find.text('2 of 2 confirmed'), findsOneWidget);
    expect(host.nativeMoves.map((r) => r.relativePath), ['assets', 'file0.bin']);
    expect(host.crossVolumeTrashConsents, [true, true]);
    expect(host.fileReads, isEmpty);
    await _tap(tester, find.text('Done'));
    expect(find.byKey(const ValueKey('assets')), findsNothing);
    expect(find.byKey(const ValueKey('file0.bin')), findsNothing);
    expect(find.byKey(const ValueKey('file1.bin')), findsOneWidget);
  });

  testWidgets('Explorer batch selection limit, back and legacy action availability', (tester) async {
    final host = _batchHost(fileCount: 55)
      ..nativeRecoverySupported = false
      ..regularMoveSupported = false
      ..folderRelocateSupported = false;
    await _mount(tester, host, _browser);
    await _tap(tester, find.byTooltip('Select items'));
    await _tap(tester, find.byTooltip('Select loaded items'));
    expect(find.text('50 selected'), findsOneWidget);
    expect(tester.widget<TextButton>(find.byKey(const ValueKey('directory-batch-move'))).onPressed, isNull);
    expect(tester.widget<TextButton>(find.byKey(const ValueKey('directory-batch-recovery'))).onPressed, isNull);
    expect(tester.widget<TextButton>(find.byKey(const ValueKey('directory-batch-copy'))).onPressed, isNotNull);
    await _tap(tester, find.byTooltip('Select loaded items'));
    expect(find.text('0 selected'), findsOneWidget);
    await _tap(tester, find.byTooltip('Select loaded items'));
    expect(find.text('50 selected'), findsOneWidget);
    await _edge(tester);
    expect(find.byTooltip('Select items'), findsOneWidget);
    expect(find.byKey(const ValueKey('directory-selection-count')), findsNothing);
    expect(host.regularCopies, isEmpty);
  });

  testWidgets('Explorer batch confirmation cannot write to replacement Host', (tester) async {
    final host = _batchHost();
    final replacement = _batchHost();
    final connection = ValueNotifier(host);
    addTearDown(connection.dispose);
    await _mount(tester, host, _browser, connection: connection);
    await _selectExplorerBatch(tester, ['assets', 'file0.bin']);
    await _tap(tester, find.byKey(const ValueKey('directory-batch-copy')));
    await _tap(tester, find.byKey(const ValueKey('target')));
    await _tap(tester, find.widgetWithText(FilledButton, 'Paste here'));
    expect(find.text('Copy 2 items?'), findsOneWidget);
    final container = ProviderScope.containerOf(
      tester.element(find.byType(WorkspaceDirectoryBrowserScreen)),
    );
    connection.value = replacement;
    container.invalidate(hostConnectionControllerProvider('host'));
    await tester.pumpAndSettle();
    await _tap(tester, find.widgetWithText(FilledButton, 'Copy'));
    expect(host.folderCopies, isEmpty);
    expect(host.regularCopies, isEmpty);
    expect(replacement.folderCopies, isEmpty);
    expect(replacement.regularCopies, isEmpty);
    expect(find.text('Copied: 2 items'), findsNothing);
  });

  testWidgets(
    'latest Git revision opens directly, shows file revision distinct from HEAD and pins context',
    (tester) async {
      final host = _Host()..fileLatest = true;
      await _mount(tester, host, _browser);
      await _openFileActions(tester);
      await _tap(tester, find.text('Compare With Latest Git Revision'));
      expect(host.latestReads.single, ('src/nested/leaf.dart', false, null));
      expect(find.text('Latest file change'), findsOneWidget);
      expect(find.text('Revision bbbbbbbb · HEAD aaaaaaaa'), findsOneWidget);
      expect(find.byType(MobileGitPatchView), findsOneWidget);
      await _tap(tester, find.byTooltip('Show full file'));
      expect(host.latestReads.last, ('src/nested/leaf.dart', true, 'a' * 40));
      expect(
        tester
            .widget<MobileGitPatchView>(find.byType(MobileGitPatchView))
            .fullContext,
        isTrue,
      );
      host.changedLatest = true;
      await _tap(tester, find.byTooltip('Show patch context'));
      expect(
        find.textContaining('Latest revision unavailable'),
        findsOneWidget,
      );
      expect(find.byType(MobileGitPatchView), findsNothing);
      await _tap(tester, find.byTooltip('Refresh latest revision'));
      expect(host.latestReads.last, ('src/nested/leaf.dart', false, null));
      expect(find.text('Revision dddddddd · HEAD cccccccc'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'viewer exposes direct latest comparison only on a capable Host',
    (tester) async {
      final host = _Host();
      await _mount(tester, host, _browser);
      await _tap(tester, find.byKey(const ValueKey('src')));
      await _tap(tester, find.byKey(const ValueKey('src/nested')));
      await _tap(tester, find.byKey(const ValueKey('src/nested/leaf.dart')));
      await _tap(tester, find.byTooltip('File actions'));
      expect(find.text('Compare With Latest Git Revision'), findsNothing);
      await _tap(tester, find.text('Copy relative path'));
      host.fileLatest = true;
      await _tap(tester, find.byTooltip('File actions'));
      await _tap(tester, find.text('Compare With Latest Git Revision'));
      expect(host.latestReads.single, ('src/nested/leaf.dart', false, null));
      expect(find.byType(MobileGitPatchView), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'Git blame distinguishes working edits, switches to HEAD and opens the exact commit',
    (tester) async {
      final host = _Host()..gitBlame = true;
      final navigator = await _mount(tester, host, _browser);
      await _openFileActions(tester);
      await _tap(tester, find.text('Git Blame'));
      expect(host.blameReads.single, (
        'src/nested/leaf.dart',
        MobileGitBlameVersion.saved,
        null,
      ));
      expect(find.text('Uncommitted changes'), findsOneWidget);
      expect(find.text('working edit'), findsOneWidget);
      await _tap(tester, find.byKey(const ValueKey('blame-line-2')));
      expect(host.blameDetails, isEmpty);
      await _tap(tester, find.text('HEAD'));
      expect(find.text('committed line'), findsOneWidget);
      expect(find.text('Uncommitted changes'), findsNothing);
      await _tap(tester, find.byKey(const ValueKey('blame-line-1')));
      expect(host.blameDetails.single, ('src/nested/leaf.dart', 1));
      expect(host.historyPatches.single, (
        'src/nested/leaf.dart',
        null,
        'a' * 40,
      ));
      expect(find.byType(MobileGitPatchView), findsOneWidget);
      navigator.currentState!.pop();
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Load more lines'));
      expect(host.blameReads.last, (
        'src/nested/leaf.dart',
        MobileGitBlameVersion.head,
        2,
      ));
      expect(find.byKey(const ValueKey('blame-line-3')), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'preview blame rejects stale pages and mismatched commit details',
    (tester) async {
      final host = _Host()
        ..gitBlame = true
        ..staleBlame = true
        ..wrongBlameCommit = true;
      await _mount(tester, host, _browser);
      await _tap(tester, find.byKey(const ValueKey('src')));
      await _tap(tester, find.byKey(const ValueKey('src/nested')));
      await _tap(tester, find.byKey(const ValueKey('src/nested/leaf.dart')));
      await _tap(tester, find.byTooltip('File actions'));
      await _tap(tester, find.text('Git Blame'));
      await _tap(tester, find.text('Load more lines'));
      expect(find.textContaining('File or HEAD changed'), findsOneWidget);
      expect(find.byKey(const ValueKey('blame-line-3')), findsNothing);
      await _tap(tester, find.byTooltip('Refresh blame'));
      await _tap(tester, find.byKey(const ValueKey('blame-line-1')));
      expect(find.textContaining('Commit change unavailable'), findsOneWidget);
      expect(host.historyPatches, isEmpty);
      host.wrongBlameCommit = false;
      await _tap(tester, find.byKey(const ValueKey('blame-line-1')));
      expect(find.byType(MobileGitPatchView), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'compare file with exact remote branch, search and full context',
    (tester) async {
      final host = _Host()..fileCompare = true;
      await _mount(tester, host, _browser);
      await _openFileActions(tester);
      await _tap(tester, find.text('Compare With Branch'));
      expect(host.fileCompareCatalogReads, ['src/nested/leaf.dart']);
      expect(find.text('Branch version → saved working file'), findsOneWidget);
      await tester.enterText(find.byType(TextField), 'origin/topic');
      await tester.pumpAndSettle();
      expect(find.text('main'), findsNothing);
      expect(find.widgetWithText(ListTile, 'origin/topic'), findsNWidgets(2));
      await _tap(
        tester,
        find.byKey(const ValueKey('file-compare-true-origin/topic')),
      );
      expect(host.fileCompareReads.single, (
        'src/nested/leaf.dart',
        'origin/topic',
        true,
        'c' * 40,
        false,
      ));
      expect(find.byType(MobileGitPatchView), findsOneWidget);
      expect(find.text('Modified in working file'), findsOneWidget);
      await _tap(tester, find.byTooltip('Show full file'));
      expect(host.fileCompareReads.last, (
        'src/nested/leaf.dart',
        'origin/topic',
        true,
        'c' * 40,
        true,
      ));
      expect(
        tester
            .widget<MobileGitPatchView>(find.byType(MobileGitPatchView))
            .fullContext,
        isTrue,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'viewer compare rejects wrong branch receipt and stale selected tip',
    (tester) async {
      final host = _Host()
        ..fileCompare = true
        ..wrongFileCompare = true;
      await _mount(tester, host, _browser);
      await _tap(tester, find.byKey(const ValueKey('src')));
      await _tap(tester, find.byKey(const ValueKey('src/nested')));
      await _tap(tester, find.byKey(const ValueKey('src/nested/leaf.dart')));
      await _tap(tester, find.byTooltip('File actions'));
      await _tap(tester, find.text('Compare With Branch'));
      await _tap(
        tester,
        find.byKey(const ValueKey('file-compare-true-origin/topic')),
      );
      expect(find.textContaining('Comparison unavailable'), findsOneWidget);
      expect(find.byType(MobileGitPatchView), findsNothing);
      await _tap(tester, find.text('Back to branches'));
      host.wrongFileCompare = false;
      host.staleFileCompare = true;
      await _tap(tester, find.byKey(const ValueKey('file-compare-false-main')));
      expect(find.textContaining('Comparison unavailable'), findsOneWidget);
      await _tap(tester, find.text('Back to branches'));
      host.staleFileCompare = false;
      await _tap(tester, find.byTooltip('Refresh branches'));
      await _tap(tester, find.byKey(const ValueKey('file-compare-false-main')));
      expect(find.byType(MobileGitPatchView), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'file history opens from Explorer, pages and compares exact merge parent',
    (tester) async {
      final host = _Host()..fileHistory = true;
      final navigator = await _mount(tester, host, _browser);
      await _openFileActions(tester);
      await _tap(tester, find.text('View File History'));
      expect(host.historyReads, [('src/nested/leaf.dart', null)]);
      expect(find.text('Merge file changes'), findsOneWidget);
      await _tap(tester, find.text('Merge file changes'));
      expect(host.historyPatches, [
        ('src/nested/leaf.dart', 'b' * 40, 'a' * 40),
      ]);
      expect(find.byType(MobileGitPatchView), findsOneWidget);
      await _tap(tester, find.byType(DropdownButton<String>));
      await _tap(tester, find.textContaining('Compare parent 2').last);
      expect(host.historyPatches.last, (
        'src/nested/leaf.dart',
        'c' * 40,
        'a' * 40,
      ));
      await _tap(tester, find.byTooltip('Copy commit SHA').first);
      navigator.currentState!.pop();
      await tester.pumpAndSettle();
      await _tap(tester, find.text('Load more history'));
      expect(host.historyReads.last, ('src/nested/leaf.dart', 1));
      expect(find.text('Merge file changes'), findsOneWidget);
      await _tap(tester, find.text('Create original file'));
      expect(host.historyPatches.last, (
        'src/nested/leaf.dart',
        null,
        'b' * 40,
      ));
      expect(find.text('Root commit · new file'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('viewer history rejects stale paging and wrong patch identity', (
    tester,
  ) async {
    final host = _Host()
      ..fileHistory = true
      ..staleFileHistory = true
      ..wrongHistoryPatch = true;
    final navigator = await _mount(tester, host, _browser);
    await _tap(tester, find.byKey(const ValueKey('src')));
    await _tap(tester, find.byKey(const ValueKey('src/nested')));
    await _tap(tester, find.byKey(const ValueKey('src/nested/leaf.dart')));
    await _tap(tester, find.byTooltip('File actions'));
    await _tap(tester, find.text('View File History'));
    await _tap(tester, find.text('Load more history'));
    expect(
      find.textContaining('History changed or the next page'),
      findsOneWidget,
    );
    expect(
      tester
          .widget<ListTile>(find.widgetWithText(ListTile, 'Merge file changes'))
          .enabled,
      isFalse,
    );
    await _tap(tester, find.byTooltip('Refresh file history'));
    await _tap(tester, find.text('Merge file changes'));
    expect(find.text('Unable to load this file revision.'), findsOneWidget);
    expect(find.byType(MobileGitPatchView), findsNothing);
    host.wrongHistoryPatch = false;
    await _tap(tester, find.text('Retry'));
    expect(find.byType(MobileGitPatchView), findsOneWidget);
    navigator.currentState!.pop();
    await tester.pumpAndSettle();
    expect(find.text('Merge file changes'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'Explorer folder shortcuts copy path and create in the selected folder',
    (tester) async {
      final host = _Host();
      final navigator = await _mount(tester, host, _browser);
      String? copied;
      final messenger = tester.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.setData') {
          copied = call.arguments['text'] as String;
        }
        return null;
      });
      addTearDown(
        () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
      );
      await tester.longPress(find.byKey(const ValueKey('src')));
      await tester.pumpAndSettle();
      expect(find.text('Open folder'), findsOneWidget);
      expect(find.text('Rename text file'), findsNothing);
      await _tap(tester, find.text('Copy relative path'));
      expect(copied, 'src');
      await _tap(tester, find.byTooltip('Actions for src'));
      await _tap(tester, find.text('New text file here'));
      expect(
        tester
            .widget<WorkspaceTextCreateScreen>(
              find.byType(WorkspaceTextCreateScreen),
            )
            .directory,
        'src',
      );
      expect(host.directories.last, ('', false));
      navigator.currentState!.pop();
      await tester.pumpAndSettle();
      expect(find.byType(WorkspaceDirectoryBrowserScreen), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('folder recovery reviews tree, confirms move and restores through recovery list', (tester) async {
    final host = _Host()..nativeRecoverySupported = true..crossVolumeRecoverySupported = true;
    await _mount(tester, host, _browser);
    await _tap(tester, find.byKey(const ValueKey('src')));
    await _tap(tester, find.byTooltip('Actions for nested'));
    await _tap(tester, find.text('Move folder to recovery'));
    expect(find.text('Move folder to recovery?'), findsOneWidget);
    expect(find.text('/src/nested'), findsOneWidget);
    expect(find.text('1 entries · 5 bytes'), findsOneWidget);
    await _tap(tester, find.text('Cancel'));
    expect(host.nativeMoves, isEmpty);
    expect(host.crossVolumeTrashConsents, isEmpty);
    expect(find.byKey(const ValueKey('src/nested')), findsOneWidget);
    await _tap(tester, find.byTooltip('Actions for nested'));
    await _tap(tester, find.text('Move folder to recovery'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Move to recovery'));
    expect(host.nativeMoves.single.relativePath, 'src/nested');
    expect(host.nativeMoves.single.isDirectory, isTrue);
    expect(host.crossVolumeTrashConsents, [true]);
    expect(find.byKey(const ValueKey('src/nested')), findsNothing);
    await _tap(tester, find.byTooltip('Folder actions'));
    await _tap(tester, find.text('Recoverable files'));
    expect(find.text('src/nested'), findsOneWidget);
    expect(find.textContaining('Cross-volume copy'), findsOneWidget);
    await _tap(tester, find.widgetWithText(TextButton, 'Restore'));
    expect(find.text('Restore this folder?'), findsOneWidget);
    expect(find.textContaining('Cross-volume restoration verifies'), findsOneWidget);
    await _tap(tester, find.text('Cancel'));
    expect(host.nativeRestores, isEmpty);
    host.rejectNativeRestore = true;
    await _tap(tester, find.widgetWithText(TextButton, 'Restore'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Restore'));
    expect(host.nativeItems, hasLength(1));
    expect(find.text('src/nested'), findsOneWidget);
    host.rejectNativeRestore = false;
    await _tap(tester, find.widgetWithText(TextButton, 'Restore'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Restore'));
    expect(host.nativeRestores, hasLength(2));
    expect(host.crossVolumeRestoreConsents, [true, true]);
    expect(host.nativeItems, isEmpty);
    expect(find.text('No recoverable files'), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('src/nested')), findsOneWidget);
    expect(host.fileReads, isEmpty);
  });

  testWidgets('binary recovery rejects uncertain receipt and never downloads file', (tester) async {
    final host = _Host()..nativeRecoverySupported = true..binaryFile = true..wrongNativeReceipt = true;
    await _mount(tester, host, _browser);
    await _openFileActions(tester);
    final sheetScroll = find.descendant(
      of: find.byType(BottomSheet), matching: find.byType(Scrollable),
    ).first;
    await tester.scrollUntilVisible(find.text('Move file to recovery'), 160, scrollable: sheetScroll);
    await _tap(tester, find.text('Move file to recovery'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Move to recovery'));
    expect(host.nativeMoves.single.relativePath, 'src/nested/leaf.dart');
    expect(host.nativeMoves.single.isDirectory, isFalse);
    expect(host.crossVolumeTrashConsents, [false]);
    expect(find.text('Recovery operation not confirmed. Check the recovery list and refresh before retrying.'), findsOneWidget);
    expect(host.fileReads, isEmpty);
    expect(find.byKey(const ValueKey('src/nested/leaf.dart')), findsOneWidget);
  });

  testWidgets('native recovery confirmation is scoped to original Host', (tester) async {
    final host = _Host()..nativeRecoverySupported = true;
    final replacement = _Host()..nativeRecoverySupported = true;
    final connection = ValueNotifier(host);
    addTearDown(connection.dispose);
    await _mount(tester, host, _browser, connection: connection);
    await _openFileActions(tester);
    final sheetScroll = find.descendant(
      of: find.byType(BottomSheet), matching: find.byType(Scrollable),
    ).first;
    await tester.scrollUntilVisible(find.text('Move file to recovery'), 160, scrollable: sheetScroll);
    await _tap(tester, find.text('Move file to recovery'));
    final container = ProviderScope.containerOf(
      tester.element(find.byType(WorkspaceDirectoryBrowserScreen)),
    );
    connection.value = replacement;
    container.invalidate(hostConnectionControllerProvider('host'));
    await tester.pumpAndSettle();
    await _tap(tester, find.widgetWithText(FilledButton, 'Move to recovery'));
    expect(host.nativeMoves, isEmpty);
    expect(replacement.nativeMoves, isEmpty);
    expect(host.fileReads, isEmpty);
  });

  testWidgets('folder copy blocks descendants, reviews bytes and keeps original tree', (tester) async {
    final host = _Host()..folderCopySupported = true;
    await _mount(tester, host, _browser);
    await _tap(tester, find.byKey(const ValueKey('src')));
    await _tap(tester, find.byTooltip('Actions for nested'));
    await _tap(tester, find.text('Copy folder'));
    expect(host.folderCopySelections, ['src/nested']);
    expect(find.text('Copied: nested'), findsOneWidget);
    final paste = find.widgetWithText(FilledButton, 'Paste here');
    await _tap(tester, find.byKey(const ValueKey('src/nested')));
    expect(tester.widget<FilledButton>(paste).onPressed, isNull);
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, paste);
    final filename = find.widgetWithText(TextFormField, 'Copy folder name');
    expect(tester.widget<TextFormField>(filename).initialValue, 'nested');
    await tester.enterText(filename, 'backup');
    await _tap(tester, find.widgetWithText(FilledButton, 'Review'));
    expect(find.text('Confirm folder copy'), findsOneWidget);
    expect(find.text('/backup'), findsOneWidget);
    expect(find.textContaining('1 entries · 5 bytes'), findsOneWidget);
    await _tap(tester, find.text('Cancel'));
    expect(host.folderCopies, isEmpty);
    expect(find.text('Copied: nested'), findsOneWidget);
    await _tap(tester, paste);
    await tester.enterText(filename, 'backup');
    await _tap(tester, find.widgetWithText(FilledButton, 'Review'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Copy'));
    expect(host.folderCopies.single.destination, 'backup');
    expect(host.folderCopyReviews, [
      ('src/nested', '', 'backup', 'c' * 64),
      ('src/nested', '', 'backup', 'c' * 64),
    ]);
    expect(find.byKey(const ValueKey('backup')), findsOneWidget);
    expect(paste, findsNothing);
    await _tap(tester, find.byKey(const ValueKey('backup')));
    expect(find.byKey(const ValueKey('backup/leaf.dart')), findsOneWidget);
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, find.byKey(const ValueKey('src')));
    expect(find.byKey(const ValueKey('src/nested')), findsOneWidget);
    expect(host.fileReads, isEmpty);
    expect(host.folderRelocations, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('duplicate folder suggests independent sibling and preserves clipboard', (tester) async {
    final host = _Host()..folderCopySupported = true;
    await _mount(tester, host, _browser);
    await _tap(tester, find.byKey(const ValueKey('src')));
    await _tap(tester, find.byTooltip('Actions for nested'));
    await _tap(tester, find.text('Copy folder'));
    await _tap(tester, find.byTooltip('Actions for nested'));
    await _tap(tester, find.text('Duplicate folder'));
    final filename = find.widgetWithText(TextFormField, 'Copy folder name');
    expect(tester.widget<TextFormField>(filename).initialValue, 'nested copy');
    await tester.enterText(filename, 'nested');
    await tester.pumpAndSettle();
    final review = find.widgetWithText(FilledButton, 'Review');
    expect(tester.widget<FilledButton>(review).onPressed, isNull);
    await _tap(tester, find.text('Cancel'));
    expect(host.folderCopies, isEmpty);
    expect(find.text('Copied: nested'), findsOneWidget);
    await _tap(tester, find.byTooltip('Actions for nested'));
    await _tap(tester, find.text('Duplicate folder'));
    await _tap(tester, review);
    await _tap(tester, find.widgetWithText(FilledButton, 'Copy'));
    expect(host.folderCopies.single.destination, 'src/nested copy');
    expect(find.byKey(const ValueKey('src/nested copy')), findsOneWidget);
    expect(find.byKey(const ValueKey('src/nested')), findsOneWidget);
    expect(find.text('Copied: nested'), findsOneWidget);
    expect(host.fileReads, isEmpty);
  });

  testWidgets('folder copy rejects stale review and uncertain receipt', (tester) async {
    final host = _Host()..folderCopySupported = true..rejectFolderCopyReview = true;
    await _mount(tester, host, _browser);
    await _tap(tester, find.byKey(const ValueKey('src')));
    await _tap(tester, find.byTooltip('Actions for nested'));
    await _tap(tester, find.text('Copy folder'));
    await _tap(tester, find.text('Paste here'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Review'));
    expect(host.folderCopies, isEmpty);
    expect(find.text('Confirm folder copy'), findsNothing);
    expect(find.text('Paste here'), findsNothing);
    host.rejectFolderCopyReview = false;
    host.badFolderCopyReceipt = true;
    await _tap(tester, find.byTooltip('Actions for nested'));
    await _tap(tester, find.text('Copy folder'));
    await _tap(tester, find.text('Paste here'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Review'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Copy'));
    expect(host.folderCopies, hasLength(1));
    expect(find.text('Folder operation not confirmed. Refresh before retrying.'), findsOneWidget);
    expect(find.text('Paste here'), findsNothing);
    expect(find.byKey(const ValueKey('src/nested')), findsOneWidget);
    expect(host.fileReads, isEmpty);
  });

  testWidgets('folder copy cannot confirm on a replacement connection', (tester) async {
    final host = _Host()..folderCopySupported = true;
    final replacement = _Host()..folderCopySupported = true;
    final connection = ValueNotifier(host);
    addTearDown(connection.dispose);
    await _mount(tester, host, _browser, connection: connection);
    await _tap(tester, find.byKey(const ValueKey('src')));
    await _tap(tester, find.byTooltip('Actions for nested'));
    await _tap(tester, find.text('Copy folder'));
    await _tap(tester, find.text('Paste here'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Review'));
    final container = ProviderScope.containerOf(
      tester.element(find.byType(WorkspaceDirectoryBrowserScreen)),
    );
    connection.value = replacement;
    container.invalidate(hostConnectionControllerProvider('host'));
    await tester.pumpAndSettle();
    await _tap(tester, find.widgetWithText(FilledButton, 'Copy'));
    expect(host.folderCopies, isEmpty);
    expect(replacement.folderCopies, isEmpty);
    expect(find.text('Paste here'), findsNothing);
  });

  testWidgets('folder rename reviews exact destination and keeps nested contents', (tester) async {
    final host = _Host()..folderRelocateSupported = true;
    await _mount(tester, host, _browser);
    await _tap(tester, find.byKey(const ValueKey('src')));
    await _tap(tester, find.byTooltip('Actions for nested'));
    await _tap(tester, find.text('Rename folder'));
    final field = find.widgetWithText(TextFormField, 'New folder name');
    final review = find.widgetWithText(FilledButton, 'Review');
    expect(tester.widget<FilledButton>(review).onPressed, isNull);
    await tester.enterText(field, '../escape');
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(review).onPressed, isNull);
    await tester.enterText(field, 'renamed');
    await _tap(tester, review);
    expect(find.text('Confirm folder rename'), findsOneWidget);
    expect(find.text('/src/renamed'), findsOneWidget);
    await _tap(tester, find.text('Cancel'));
    expect(host.folderRelocations, isEmpty);
    await _tap(tester, find.byTooltip('Actions for nested'));
    await _tap(tester, find.text('Rename folder'));
    await tester.enterText(field, 'renamed');
    await _tap(tester, review);
    await _tap(tester, find.widgetWithText(FilledButton, 'Rename'));
    expect(host.folderRelocations.single.destination, 'src/renamed');
    expect(find.byKey(const ValueKey('src/nested')), findsNothing);
    await _tap(tester, find.byKey(const ValueKey('src/renamed')));
    expect(find.byKey(const ValueKey('src/renamed/leaf.dart')), findsOneWidget);
    expect(host.fileReads, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('folder cut rejects same folder and descendant, then moves after confirmation', (tester) async {
    final host = _Host()..folderRelocateSupported = true;
    await _mount(tester, host, _browser);
    await _tap(tester, find.byKey(const ValueKey('src')));
    await _tap(tester, find.byTooltip('Actions for nested'));
    await _tap(tester, find.text('Cut folder'));
    expect(host.folderSelections, ['src/nested']);
    expect(find.text('Cut: nested'), findsOneWidget);
    final paste = find.widgetWithText(FilledButton, 'Paste here');
    expect(tester.widget<FilledButton>(paste).onPressed, isNull);
    await _tap(tester, find.byKey(const ValueKey('src/nested')));
    expect(tester.widget<FilledButton>(paste).onPressed, isNull);
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, paste);
    expect(find.text('Move cut folder?'), findsOneWidget);
    expect(find.text('/nested'), findsOneWidget);
    await _tap(tester, find.text('Cancel'));
    expect(host.folderRelocations, isEmpty);
    await _tap(tester, paste);
    await _tap(tester, find.widgetWithText(FilledButton, 'Move'));
    expect(host.folderReviews, [
      ('src/nested', '', 'nested', 'e' * 64),
      ('src/nested', '', 'nested', 'e' * 64),
    ]);
    expect(host.folderRelocations.single.destination, 'nested');
    expect(find.byKey(const ValueKey('nested')), findsOneWidget);
    expect(paste, findsNothing);
    await _tap(tester, find.byKey(const ValueKey('nested')));
    expect(find.byKey(const ValueKey('nested/leaf.dart')), findsOneWidget);
    expect(host.fileReads, isEmpty);
  });

  testWidgets('folder operations refuse stale review and uncertain result', (tester) async {
    final host = _Host()..folderRelocateSupported = true..rejectFolderReview = true;
    await _mount(tester, host, _browser);
    await _tap(tester, find.byKey(const ValueKey('src')));
    await _tap(tester, find.byTooltip('Actions for nested'));
    await _tap(tester, find.text('Cut folder'));
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, find.text('Paste here'));
    expect(find.text('Move cut folder?'), findsNothing);
    expect(host.folderRelocations, isEmpty);
    expect(find.text('Paste here'), findsNothing);
    host.rejectFolderReview = false;
    host.badFolderReceipt = true;
    await _tap(tester, find.byKey(const ValueKey('src')));
    await _tap(tester, find.byTooltip('Actions for nested'));
    await _tap(tester, find.text('Cut folder'));
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, find.text('Paste here'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Move'));
    expect(host.folderRelocations, hasLength(1));
    expect(find.text('Folder operation not confirmed. Refresh before retrying.'), findsOneWidget);
    expect(find.text('Paste here'), findsNothing);
    expect(host.fileReads, isEmpty);
  });

  testWidgets('folder confirmation cannot cross a replaced Host connection', (tester) async {
    final host = _Host()..folderRelocateSupported = true;
    final replacement = _Host()..folderRelocateSupported = true;
    final connection = ValueNotifier(host);
    addTearDown(connection.dispose);
    await _mount(tester, host, _browser, connection: connection);
    await _tap(tester, find.byKey(const ValueKey('src')));
    await _tap(tester, find.byTooltip('Actions for nested'));
    await _tap(tester, find.text('Cut folder'));
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, find.text('Paste here'));
    final container = ProviderScope.containerOf(
      tester.element(find.byType(WorkspaceDirectoryBrowserScreen)),
    );
    connection.value = replacement;
    container.invalidate(hostConnectionControllerProvider('host'));
    await tester.pumpAndSettle();
    await _tap(tester, find.widgetWithText(FilledButton, 'Move'));
    expect(host.folderRelocations, isEmpty);
    expect(replacement.folderRelocations, isEmpty);
    expect(find.text('Paste here'), findsNothing);
  });

  testWidgets('older Host hides directory mutation actions', (tester) async {
    final host = _Host();
    await _mount(tester, host, _browser);
    await _tap(tester, find.byTooltip('Actions for src'));
    expect(find.text('Cut folder'), findsNothing);
    expect(find.text('Rename folder'), findsNothing);
    expect(find.text('Copy folder'), findsNothing);
    expect(find.text('Duplicate folder'), findsNothing);
    expect(find.text('Move folder to recovery'), findsNothing);
  });

  testWidgets('regular copy pastes binary files without downloading and keeps the source', (tester) async {
    final host = _Host()..regularCopySupported = true..binaryFile = true;
    await _mount(tester, host, _browser);
    await _openFileActions(tester);
    expect(find.text('Copy text file'), findsNothing);
    expect(find.text('Duplicate file'), findsOneWidget);
    await _tap(tester, find.text('Copy file'));
    expect(host.regularCopySelections, ['src/nested/leaf.dart']);
    expect(host.fileReads, isEmpty);
    expect(host.regularCopies, isEmpty);
    expect(find.text('Copied: leaf.dart'), findsOneWidget);
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, find.text('Paste here'));
    expect(find.text('Paste file'), findsOneWidget);
    final filename = find.widgetWithText(TextFormField, 'Copy filename');
    expect(tester.widget<TextFormField>(filename).initialValue, 'leaf.dart');
    await tester.enterText(filename, 'photo.bin');
    await _tap(tester, find.widgetWithText(FilledButton, 'Review'));
    expect(find.text('/src/photo.bin'), findsOneWidget);
    await _tap(tester, find.text('Cancel'));
    expect(host.regularCopies, isEmpty);
    expect(find.text('Copied: leaf.dart'), findsOneWidget);
    await _tap(tester, find.text('Paste here'));
    await tester.enterText(filename, 'photo.bin');
    await _tap(tester, find.widgetWithText(FilledButton, 'Review'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Copy'));
    expect(host.regularCopyReviews, [
      ('src/nested/leaf.dart', 'src', 'photo.bin', 'c' * 64),
      ('src/nested/leaf.dart', 'src', 'photo.bin', 'c' * 64),
    ]);
    expect(host.regularCopies.single.destination, 'src/photo.bin');
    expect(host.fileReads, isEmpty);
    expect(host.copyRequests, 0);
    expect(host.sourceMoved, isFalse);
    expect(find.byKey(const ValueKey('src/photo.bin')), findsOneWidget);
    expect(find.text('Paste here'), findsNothing);
    await _tap(tester, find.byKey(const ValueKey('src/nested')));
    expect(find.byKey(const ValueKey('src/nested/leaf.dart')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('regular duplicate suggests sibling name and preserves clipboard on cancel', (tester) async {
    final host = _Host()..regularCopySupported = true;
    await _mount(tester, host, _browser);
    await _openFileActions(tester);
    await _tap(tester, find.text('Copy file'));
    await _tap(tester, find.byTooltip('Actions for leaf.dart'));
    await _tap(tester, find.text('Duplicate file'));
    final filename = find.widgetWithText(TextFormField, 'Copy filename');
    expect(tester.widget<TextFormField>(filename).initialValue, 'leaf copy.dart');
    await tester.enterText(filename, 'leaf.dart');
    final review = find.widgetWithText(FilledButton, 'Review');
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(review).onPressed, isNull);
    await _tap(tester, find.text('Cancel'));
    expect(host.regularCopies, isEmpty);
    expect(find.text('Copied: leaf.dart'), findsOneWidget);
    await _tap(tester, find.byTooltip('Actions for leaf.dart'));
    await _tap(tester, find.text('Duplicate file'));
    await _tap(tester, review);
    await _tap(tester, find.widgetWithText(FilledButton, 'Copy'));
    expect(host.regularCopies.single.destination, 'src/nested/leaf copy.dart');
    expect(find.byKey(const ValueKey('src/nested/leaf copy.dart')), findsOneWidget);
    expect(find.byKey(const ValueKey('src/nested/leaf.dart')), findsOneWidget);
    expect(find.text('Copied: leaf.dart'), findsOneWidget);
    expect(host.fileReads, isEmpty);
  });

  testWidgets('regular copy rejects stale review and clears uncertain write', (tester) async {
    final host = _Host()..regularCopySupported = true..rejectRegularCopyReview = true;
    await _mount(tester, host, _browser);
    await _openFileActions(tester);
    await _tap(tester, find.text('Copy file'));
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, find.text('Paste here'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Review'));
    expect(find.text('Confirm file copy'), findsNothing);
    expect(host.regularCopies, isEmpty);
    expect(find.text('Copied: leaf.dart'), findsOneWidget);
    host.rejectRegularCopyReview = false;
    host.badRegularCopyReceipt = true;
    await _tap(tester, find.text('Paste here'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Review'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Copy'));
    expect(host.regularCopies, hasLength(1));
    expect(find.text('Copy not confirmed. Refresh before copying again.'), findsOneWidget);
    expect(find.text('Paste here'), findsNothing);
    expect(host.fileReads, isEmpty);
  });

  testWidgets('regular copy cannot confirm after connection replacement', (tester) async {
    final host = _Host()..regularCopySupported = true;
    final replacement = _Host()..regularCopySupported = true;
    final connection = ValueNotifier(host);
    addTearDown(connection.dispose);
    await _mount(tester, host, _browser, connection: connection);
    await _openFileActions(tester);
    await _tap(tester, find.text('Copy file'));
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, find.text('Paste here'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Review'));
    final container = ProviderScope.containerOf(
      tester.element(find.byType(WorkspaceDirectoryBrowserScreen)),
    );
    connection.value = replacement;
    container.invalidate(hostConnectionControllerProvider('host'));
    await tester.pumpAndSettle();
    await _tap(tester, find.widgetWithText(FilledButton, 'Copy'));
    expect(host.regularCopies, isEmpty);
    expect(replacement.regularCopies, isEmpty);
    expect(find.text('Paste here'), findsNothing);
  });

  testWidgets('regular cut moves a binary file after Host review without reading its contents', (tester) async {
    final host = _Host()..regularMoveSupported = true..binaryFile = true;
    await _mount(tester, host, _browser);
    await _openFileActions(tester);
    expect(find.text('Cut text file'), findsNothing);
    await _tap(tester, find.text('Cut file'));
    expect(find.text('Cut: leaf.dart'), findsOneWidget);
    expect(host.moveSelections, ['src/nested/leaf.dart']);
    expect(host.fileReads, isEmpty);
    expect(host.regularMoves, isEmpty);
    final paste = find.widgetWithText(FilledButton, 'Paste here');
    expect(tester.widget<FilledButton>(paste).onPressed, isNull);
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, paste);
    expect(find.text('Move cut file?'), findsOneWidget);
    expect(find.text('/src/nested/leaf.dart'), findsOneWidget);
    expect(find.text('/src/leaf.dart'), findsOneWidget);
    await _tap(tester, find.text('Cancel'));
    expect(host.regularMoves, isEmpty);
    expect(find.text('Cut: leaf.dart'), findsOneWidget);
    await _tap(tester, paste);
    await _tap(tester, find.widgetWithText(FilledButton, 'Move'));
    expect(host.moveReviews, [
      ('src/nested/leaf.dart', 'src', 'a' * 64),
      ('src/nested/leaf.dart', 'src', 'a' * 64),
    ]);
    expect(host.regularMoves.single.destination, 'src/leaf.dart');
    expect(host.regularMoves.single.token, 'b' * 64);
    expect(host.fileReads, isEmpty);
    expect(host.moves, isEmpty);
    expect(host.copyRequests, 0);
    expect(find.byKey(const ValueKey('src/leaf.dart')), findsOneWidget);
    expect(paste, findsNothing);
    await _tap(tester, find.byKey(const ValueKey('src/nested')));
    expect(find.byKey(const ValueKey('src/nested/leaf.dart')), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('regular cut rejects stale selection and uncertain move without retry', (tester) async {
    final host = _Host()..regularMoveSupported = true..staleRegularMove = true;
    await _mount(tester, host, _browser);
    await _openFileActions(tester);
    await _tap(tester, find.text('Cut file'));
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, find.text('Paste here'));
    expect(find.text('Move cut file?'), findsNothing);
    expect(host.regularMoves, isEmpty);
    expect(find.text('Paste here'), findsNothing);
    host.staleRegularMove = false;
    host.badRegularMoveReceipt = true;
    await _tap(tester, find.byKey(const ValueKey('src/nested')));
    await _tap(tester, find.byTooltip('Actions for leaf.dart'));
    await _tap(tester, find.text('Cut file'));
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, find.text('Paste here'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Move'));
    expect(host.regularMoves, hasLength(1));
    expect(host.fileReads, isEmpty);
    expect(host.sourceMoved, isFalse);
    expect(find.text('Move not confirmed. Refresh before cutting again.'), findsOneWidget);
    expect(find.text('Paste here'), findsNothing);
  });

  testWidgets('regular cut selection is scoped to the current connection', (tester) async {
    final host = _Host()..regularMoveSupported = true;
    final replacement = _Host()..regularMoveSupported = true;
    final connection = ValueNotifier(host);
    addTearDown(connection.dispose);
    await _mount(tester, host, _browser, connection: connection);
    await _openFileActions(tester);
    await _tap(tester, find.text('Cut file'));
    await _tap(tester, find.byTooltip('Clear cut file'));
    expect(host.regularMoves, isEmpty);
    expect(find.text('Paste here'), findsNothing);
    await _tap(tester, find.byTooltip('Actions for leaf.dart'));
    await _tap(tester, find.text('Cut file'));
    await _tap(tester, find.byTooltip('Parent folder'));
    await _tap(tester, find.text('Paste here'));
    final container = ProviderScope.containerOf(
      tester.element(find.byType(WorkspaceDirectoryBrowserScreen)),
    );
    connection.value = replacement;
    container.invalidate(hostConnectionControllerProvider('host'));
    await tester.pumpAndSettle();
    await _tap(tester, find.widgetWithText(FilledButton, 'Move'));
    expect(host.regularMoves, isEmpty);
    expect(replacement.regularMoves, isEmpty);
    expect(find.text('Paste here'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'cut selects without moving, disables same folder, and moves through existing Host API',
    (tester) async {
      final host = _Host()
        ..fileContent = '\ufeff中文\r\nline\r\n'
        ..createEnabled = false;
      await _mount(tester, host, _browser);
      await _openFileActions(tester);
      expect(find.text('Copy text file'), findsNothing);
      await _tap(tester, find.text('Cut text file'));
      expect(find.text('Cut: leaf.dart'), findsOneWidget);
      expect(host.moves, isEmpty);
      expect(host.sourceMoved, isFalse);
      expect(
        find.byKey(const ValueKey('src/nested/leaf.dart')),
        findsOneWidget,
      );
      expect(
        tester
            .widget<FilledButton>(
              find.widgetWithText(FilledButton, 'Paste here'),
            )
            .onPressed,
        isNull,
      );
      await _tap(tester, find.byTooltip('Parent folder'));
      await _tap(tester, find.text('Paste here'));
      expect(find.text('Move cut text file?'), findsOneWidget);
      expect(find.text('From: /src/nested/leaf.dart'), findsOneWidget);
      expect(find.text('To folder: /src'), findsOneWidget);
      expect(find.text('Filename: leaf.dart'), findsOneWidget);
      expect(find.byType(TextFormField), findsNothing);
      await _tap(tester, find.text('Cancel'));
      expect(host.moves, isEmpty);
      expect(find.text('Cut: leaf.dart'), findsOneWidget);
      await _tap(tester, find.text('Paste here'));
      await _tap(tester, find.widgetWithText(FilledButton, 'Move'));
      expect(host.moves, [
        (
          'src/nested/leaf.dart',
          'src',
          crypto.sha256.convert(utf8.encode(host.fileContent)).toString(),
        ),
      ]);
      expect(host.copyRequests, 0);
      expect(host.copies, {'src/leaf.dart': host.fileContent});
      expect(host.sourceMoved, isTrue);
      expect(find.byKey(const ValueKey('src/leaf.dart')), findsOneWidget);
      expect(find.text('Paste here'), findsNothing);
      await _tap(tester, find.byKey(const ValueKey('src/nested')));
      expect(find.byKey(const ValueKey('src/nested/leaf.dart')), findsNothing);
      expect(find.text('This folder is empty'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'cut conflicts preserve original and uncertain move is not retried',
    (tester) async {
      final host = _Host();
      await _mount(tester, host, _browser);
      await _openFileActions(tester);
      await _tap(tester, find.text('Cut text file'));
      await _tap(tester, find.byTooltip('Parent folder'));
      await _tap(tester, find.text('Paste here'));
      host.fileContent = 'changed by another Agent';
      await _tap(tester, find.widgetWithText(FilledButton, 'Move'));
      expect(host.moves.length, 1);
      expect(host.sourceMoved, isFalse);
      expect(host.copies, isEmpty);
      expect(
        find.textContaining('Source changed or destination already exists'),
        findsOneWidget,
      );
      expect(find.text('Paste here'), findsNothing);

      Future<void> cutAgain() async {
        await _tap(tester, find.byKey(const ValueKey('src/nested')));
        await _tap(tester, find.byTooltip('Actions for leaf.dart'));
        await _tap(tester, find.text('Cut text file'));
        await _tap(tester, find.byTooltip('Parent folder'));
      }

      host.copies['src/leaf.dart'] = 'existing';
      await cutAgain();
      await _tap(tester, find.text('Paste here'));
      await _tap(tester, find.widgetWithText(FilledButton, 'Move'));
      expect(host.moves.length, 2);
      expect(host.copies['src/leaf.dart'], 'existing');
      expect(host.sourceMoved, isFalse);
      expect(find.text('Paste here'), findsNothing);
      host.copies.clear();
      host.wrongMoveReceipt = true;
      await cutAgain();
      await _tap(tester, find.text('Paste here'));
      await _tap(tester, find.widgetWithText(FilledButton, 'Move'));
      expect(host.moves.length, 3);
      expect(host.copyRequests, 0);
      expect(find.textContaining('Move not confirmed'), findsOneWidget);
      expect(find.text('Paste here'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'cut selection clears without mutation and connection replacement blocks confirmation',
    (tester) async {
      final host = _Host();
      final replacement = _Host();
      final connection = ValueNotifier(host);
      addTearDown(connection.dispose);
      await _mount(tester, host, _browser, connection: connection);
      await _openFileActions(tester);
      await _tap(tester, find.text('Cut text file'));
      await _tap(tester, find.byTooltip('Clear cut file'));
      expect(host.moves, isEmpty);
      expect(find.text('Paste here'), findsNothing);
      await _tap(tester, find.byTooltip('Actions for leaf.dart'));
      await _tap(tester, find.text('Cut text file'));
      await _tap(tester, find.byTooltip('Parent folder'));
      await _tap(tester, find.text('Paste here'));
      final container = ProviderScope.containerOf(
        tester.element(find.byType(WorkspaceDirectoryBrowserScreen)),
      );
      connection.value = replacement;
      container.invalidate(hostConnectionControllerProvider('host'));
      await tester.pumpAndSettle();
      await _tap(tester, find.widgetWithText(FilledButton, 'Move'));
      expect(host.moves, isEmpty);
      expect(replacement.moves, isEmpty);
      expect(find.text('Paste here'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('unsupported and binary files cannot be cut', (tester) async {
    final host = _Host()..textMutations = false;
    await _mount(tester, host, _browser);
    await _openFileActions(tester);
    expect(find.text('Cut text file'), findsNothing);
    expect(find.text('Copy text file'), findsOneWidget);
    await _tap(tester, find.text('Copy text file'));
    await _tap(tester, find.byTooltip('Clear copied file'));
    host.textMutations = true;
    host.binaryFile = true;
    await _tap(tester, find.byTooltip('Actions for leaf.dart'));
    await _tap(tester, find.text('Cut text file'));
    expect(
      find.textContaining('Cut requires a complete verified UTF-8'),
      findsOneWidget,
    );
    expect(find.text('Paste here'), findsNothing);
    expect(host.moves, isEmpty);
  });

  testWidgets(
    'copy into a different folder reviews source and target and keeps exact contents',
    (tester) async {
      final host = _Host()..fileContent = '\ufeff中文\r\nline 2\r\n';
      await _mount(tester, host, _browser);
      await _openFileActions(tester);
      await _tap(tester, find.text('Copy text file'));
      expect(find.text('Copied: leaf.dart'), findsOneWidget);
      expect(host.copyRequests, 0);
      await _tap(tester, find.byTooltip('Parent folder'));
      await _tap(tester, find.text('Paste here'));
      expect(find.text('From: /src/nested/leaf.dart'), findsOneWidget);
      expect(find.text('To folder: /src'), findsOneWidget);
      expect(find.text('leaf.dart'), findsOneWidget);
      await _tap(tester, find.text('Cancel'));
      expect(host.copyRequests, 0);
      expect(find.text('Paste here'), findsOneWidget);
      await _tap(tester, find.text('Paste here'));
      final name = find.widgetWithText(TextFormField, 'Paste filename');
      final paste = find.widgetWithText(FilledButton, 'Paste');
      await tester.enterText(name, '../escape');
      await tester.pumpAndSettle();
      expect(tester.widget<FilledButton>(paste).onPressed, isNull);
      await tester.enterText(name, 'leaf.dart');
      await _tap(tester, paste);
      expect(host.fileReads, ['src/nested/leaf.dart', 'src/nested/leaf.dart']);
      expect(host.copies, {'src/leaf.dart': host.fileContent});
      expect(host.copyRequests, 1);
      expect(find.byKey(const ValueKey('src/leaf.dart')), findsOneWidget);
      expect(find.text('Paste here'), findsNothing);
      expect(find.text('New text file'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'copy paste rejects stale source, preserves selection for conflicts, and clears uncertain copies',
    (tester) async {
      final host = _Host();
      await _mount(tester, host, _browser);
      await _openFileActions(tester);
      await _tap(tester, find.text('Copy text file'));
      await _tap(tester, find.byTooltip('Parent folder'));
      await _tap(tester, find.text('Paste here'));
      host.fileContent = 'modified by another Agent';
      await _tap(tester, find.widgetWithText(FilledButton, 'Paste'));
      expect(host.copyRequests, 0);
      expect(
        find.textContaining('Source changed or unavailable'),
        findsOneWidget,
      );
      expect(find.text('Paste here'), findsNothing);
      await _tap(tester, find.byKey(const ValueKey('src/nested')));
      await _tap(tester, find.byTooltip('Actions for leaf.dart'));
      await _tap(tester, find.text('Copy text file'));
      await _tap(tester, find.byTooltip('Parent folder'));
      host.copies['src/leaf.dart'] = 'existing';
      await _tap(tester, find.text('Paste here'));
      await _tap(tester, find.widgetWithText(FilledButton, 'Paste'));
      expect(host.copyRequests, 1);
      expect(host.copies['src/leaf.dart'], 'existing');
      expect(find.textContaining('Destination already exists'), findsOneWidget);
      expect(find.text('Paste here'), findsOneWidget);
      host.wrongCopyReceipt = true;
      await _tap(tester, find.text('Paste here'));
      await tester.enterText(
        find.widgetWithText(TextFormField, 'Paste filename'),
        'other.dart',
      );
      await _tap(tester, find.widgetWithText(FilledButton, 'Paste'));
      expect(host.copyRequests, 2);
      expect(find.textContaining('Paste not confirmed'), findsOneWidget);
      expect(find.text('Paste here'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'same folder paste proposes copy filename and clear removes selection',
    (tester) async {
      final host = _Host();
      await _mount(tester, host, _browser);
      await _openFileActions(tester);
      await _tap(tester, find.text('Copy text file'));
      await _tap(tester, find.text('Paste here'));
      expect(find.text('leaf copy.dart'), findsOneWidget);
      await tester.enterText(
        find.widgetWithText(TextFormField, 'Paste filename'),
        'LEAF.DART',
      );
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<FilledButton>(find.widgetWithText(FilledButton, 'Paste'))
            .onPressed,
        isNull,
      );
      await _tap(tester, find.text('Cancel'));
      await _tap(tester, find.byTooltip('Clear copied file'));
      expect(find.text('Paste here'), findsNothing);
      expect(host.copyRequests, 0);
    },
  );

  testWidgets('binary and mismatched source cannot enter the copy tray', (
    tester,
  ) async {
    final host = _Host()..binaryFile = true;
    await _mount(tester, host, _browser);
    await _openFileActions(tester);
    await _tap(tester, find.text('Copy text file'));
    expect(
      find.textContaining('Copy requires a complete verified UTF-8'),
      findsOneWidget,
    );
    expect(find.text('Paste here'), findsNothing);
    host.binaryFile = false;
    host.wrongReadPath = true;
    await _tap(tester, find.byTooltip('Actions for leaf.dart'));
    await _tap(tester, find.text('Copy text file'));
    expect(find.text('Paste here'), findsNothing);
    expect(host.copyRequests, 0);
  });

  testWidgets(
    'connection replacement clears copy selection and rejects an open paste confirmation',
    (tester) async {
      final host = _Host();
      final replacement = _Host();
      final connection = ValueNotifier(host);
      addTearDown(connection.dispose);
      await _mount(tester, host, _browser, connection: connection);
      await _openFileActions(tester);
      await _tap(tester, find.text('Copy text file'));
      await _tap(tester, find.byTooltip('Parent folder'));
      await _tap(tester, find.text('Paste here'));
      final container = ProviderScope.containerOf(
        tester.element(find.byType(WorkspaceDirectoryBrowserScreen)),
      );
      connection.value = replacement;
      container.invalidate(hostConnectionControllerProvider('host'));
      await tester.pumpAndSettle();
      await _tap(tester, find.widgetWithText(FilledButton, 'Paste'));
      expect(host.copyRequests, 0);
      expect(replacement.copyRequests, 0);
      expect(find.text('Paste here'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'duplicate via Explorer confirms portable name and preserves exact bytes',
    (tester) async {
      final host = _Host()..fileContent = '\ufeff中文\r\nsecond\r\n';
      await _mount(tester, host, _browser);
      await _openFileActions(tester);
      await _tap(tester, find.text('Duplicate text file'));
      expect(find.text('Duplicate text file?'), findsOneWidget);
      expect(host.copyRequests, 0);
      final name = find.widgetWithText(TextFormField, 'Copy filename');
      final confirm = find.widgetWithText(FilledButton, 'Create copy');
      expect(find.text('leaf copy.dart'), findsOneWidget);
      await tester.enterText(name, '../escape');
      await tester.pumpAndSettle();
      expect(tester.widget<FilledButton>(confirm).onPressed, isNull);
      await tester.enterText(name, 'LEAF.DART');
      await tester.pumpAndSettle();
      expect(tester.widget<FilledButton>(confirm).onPressed, isNull);
      await tester.enterText(name, 'leaf 副本.dart');
      await _tap(tester, confirm);
      expect(host.fileReads, ['src/nested/leaf.dart', 'src/nested/leaf.dart']);
      expect(host.copies, {'src/nested/leaf 副本.dart': host.fileContent});
      expect(
        find.byKey(const ValueKey('src/nested/leaf 副本.dart')),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'viewer duplicate rejects stale source, conflicts and uncertain receipts',
    (tester) async {
      final host = _Host();
      await _mount(tester, host, _browser);
      await _tap(tester, find.byKey(const ValueKey('src')));
      await _tap(tester, find.byKey(const ValueKey('src/nested')));
      await _tap(tester, find.byKey(const ValueKey('src/nested/leaf.dart')));
      Future<void> review() async {
        await _tap(tester, find.byTooltip('File actions'));
        await _tap(tester, find.text('Duplicate text file'));
      }

      await review();
      host.fileContent = 'changed by another Agent';
      await _tap(tester, find.widgetWithText(FilledButton, 'Create copy'));
      expect(host.copyRequests, 0);
      expect(
        find.textContaining('Source changed or unavailable'),
        findsOneWidget,
      );
      await _tap(tester, find.byTooltip('File actions'));
      await _tap(tester, find.text('Reload file'));
      host.copies['src/nested/leaf copy.dart'] = 'existing';
      await review();
      await _tap(tester, find.widgetWithText(FilledButton, 'Create copy'));
      expect(host.copyRequests, 1);
      expect(host.copies['src/nested/leaf copy.dart'], 'existing');
      expect(find.textContaining('Destination already exists'), findsOneWidget);
      host.wrongCopyReceipt = true;
      await review();
      await tester.enterText(
        find.widgetWithText(TextFormField, 'Copy filename'),
        'other.dart',
      );
      await _tap(tester, find.widgetWithText(FilledButton, 'Create copy'));
      expect(host.copyRequests, 2);
      expect(find.textContaining('Copy not confirmed'), findsOneWidget);
      expect(find.byType(WorkspaceFileViewerScreen), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('older Host without create support hides duplicate', (
    tester,
  ) async {
    final host = _Host()..createEnabled = false;
    await _mount(tester, host, _browser);
    await _openFileActions(tester);
    expect(find.text('View File History'), findsNothing);
    expect(find.text('Copy text file'), findsNothing);
    expect(find.text('Paste here'), findsNothing);
    expect(find.text('Duplicate text file'), findsNothing);
    await _tap(tester, find.text('Open file'));
    await _tap(tester, find.byTooltip('File actions'));
    expect(find.text('Duplicate text file'), findsNothing);
  });

  testWidgets('regular rename uses Host review without downloading the binary file', (tester) async {
    final host = _Host()..regularRenameSupported = true..binaryFile = true;
    await _mount(tester, host, _browser);
    await _openFileActions(tester);
    expect(find.text('Rename text file'), findsNothing);
    await _tap(tester, find.text('Rename file'));
    final reviewButton = find.widgetWithText(FilledButton, 'Review');
    expect(tester.widget<FilledButton>(reviewButton).onPressed, isNull);
    await tester.enterText(find.widgetWithText(TextFormField, 'New filename'), '../bad');
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(reviewButton).onPressed, isNull);
    await tester.enterText(find.widgetWithText(TextFormField, 'New filename'), 'image.bin');
    await _tap(tester, reviewButton);
    expect(find.text('Confirm rename'), findsOneWidget);
    expect(find.text('src/nested/image.bin'), findsOneWidget);
    expect(host.regularRenames, isEmpty);
    expect(host.fileReads, isEmpty);
    await _tap(tester, find.text('Cancel'));
    expect(host.regularRenames, isEmpty);
    await _tap(tester, find.byTooltip('Actions for leaf.dart'));
    await _tap(tester, find.text('Rename file'));
    await tester.enterText(find.widgetWithText(TextFormField, 'New filename'), 'image.bin');
    await _tap(tester, reviewButton);
    await _tap(tester, find.widgetWithText(FilledButton, 'Rename'));
    expect(host.regularRenameReviews, [
      ('src/nested/leaf.dart', 'image.bin'),
      ('src/nested/leaf.dart', 'image.bin'),
    ]);
    expect(host.regularRenames, hasLength(1));
    expect(host.fileReads, isEmpty);
    expect(find.byKey(const ValueKey('src/nested/image.bin')), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('regular rename rejects wrong review or receipt without retrying', (tester) async {
    final host = _Host()..regularRenameSupported = true..badRegularRenameReview = true;
    await _mount(tester, host, _browser);
    await _openFileActions(tester);
    await _tap(tester, find.text('Rename file'));
    await tester.enterText(find.widgetWithText(TextFormField, 'New filename'), 'image.bin');
    await _tap(tester, find.widgetWithText(FilledButton, 'Review'));
    expect(find.text('Confirm rename'), findsNothing);
    expect(host.regularRenames, isEmpty);
    host.badRegularRenameReview = false;
    host.badRegularRenameReceipt = true;
    await _tap(tester, find.byTooltip('Actions for leaf.dart'));
    await _tap(tester, find.text('Rename file'));
    await tester.enterText(find.widgetWithText(TextFormField, 'New filename'), 'image.bin');
    await _tap(tester, find.widgetWithText(FilledButton, 'Review'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Rename'));
    expect(host.regularRenames, hasLength(1));
    expect(find.text('Rename not confirmed. Refresh the folder before retrying.'), findsOneWidget);
    expect(host.fileReads, isEmpty);
    expect(find.byKey(const ValueKey('src/nested/leaf.dart')), findsOneWidget);
  });

  testWidgets(
    'file rename shortcut uses fresh verified text and explicit confirmation',
    (tester) async {
      final host = _Host();
      final navigator = await _mount(tester, host, _browser);
      await _openFileActions(tester);
      await _tap(tester, find.text('Rename text file'));
      expect(find.text('Rename text file on host?'), findsOneWidget);
      expect(host.fileReads, ['src/nested/leaf.dart']);
      expect(host.renames, isEmpty);
      await _tap(tester, find.text('Cancel'));
      expect(host.renames, isEmpty);
      navigator.currentState!.pop();
      await tester.pumpAndSettle();
      await _tap(tester, find.byTooltip('Actions for leaf.dart'));
      await _tap(tester, find.text('Rename text file'));
      await tester.enterText(
        find.widgetWithText(TextFormField, 'New filename'),
        'renamed.dart',
      );
      await _tap(tester, find.widgetWithText(FilledButton, 'Rename'));
      expect(host.renames, [
        (
          'src/nested/leaf.dart',
          'renamed.dart',
          crypto.sha256.convert(utf8.encode(_Host.content)).toString(),
        ),
      ]);
      expect(
        find.byKey(const ValueKey('src/nested/renamed.dart')),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'binary and mismatched replies cannot start text mutation shortcuts',
    (tester) async {
      final host = _Host()..binaryFile = true;
      final navigator = await _mount(tester, host, _browser);
      await _openFileActions(tester);
      await _tap(tester, find.text('Rename text file'));
      expect(find.text('Rename text file on host?'), findsNothing);
      expect(
        find.textContaining('requires a complete supported UTF-8 text file'),
        findsOneWidget,
      );
      expect(host.renames, isEmpty);
      navigator.currentState!.pop();
      await tester.pumpAndSettle();
      host.binaryFile = false;
      host.wrongReadPath = true;
      await _tap(tester, find.byTooltip('Actions for leaf.dart'));
      await _tap(tester, find.text('Rename text file'));
      expect(find.textContaining('Host returned another file'), findsOneWidget);
      expect(find.text('Rename text file on host?'), findsNothing);
      expect(host.renames, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('read-only Host omits text shortcuts', (tester) async {
    final host = _Host()..textMutations = false;
    await _mount(tester, host, _browser);
    await _openFileActions(tester);
    expect(find.text('Open file'), findsOneWidget);
    expect(find.text('View Git Changes'), findsOneWidget);
    expect(find.text('Edit text'), findsNothing);
    expect(find.text('Rename text file'), findsNothing);
    expect(find.text('Move text file'), findsNothing);
    expect(find.text('Move text file to recovery'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'search result viewer navigates within and across files, paging at boundary and rejecting stale matches',
    (tester) async {
      final host = _Host();
      final cursor = _ResultCursor();
      final navigator = await _mount(
        tester,
        host,
        WorkspaceContentSearchScreen(
          workspaceId: 'workspace',
          cursorClient: cursor,
          search: (_, _) async =>
              throw StateError('Legacy search must not run'),
          openHit: (_) async => throw StateError('Use result navigator'),
          quickOpen: () async {},
          resultViewer: (hit, index, navigation, loading) =>
              WorkspaceFileViewerScreen(
                key: ValueKey(index),
                hostId: 'host',
                workspaceId: 'workspace',
                relativePath: hit.relativePath,
                contentHit: hit,
                searchNavigation: navigation,
                searchNavigationBusy: loading,
              ),
        ),
      );
      await tester.enterText(find.byType(TextField), 'needle');
      await tester.pump();
      await tester.tap(find.byTooltip('Search workspace'));
      await tester.pump();
      expect(cursor.requests, [0]);
      cursor.pages[0].complete(
        _page([_hit('src/a.dart', 1), _hit('src/a.dart', 2)], 2),
      );
      await tester.pumpAndSettle();
      await _tap(tester, find.byTooltip('Next match'));
      expect(find.text('Match 1 / 2 loaded'), findsOneWidget);
      expect(find.text('Line 1 · Column 1'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('workspace-search-located-line')),
        findsOneWidget,
      );
      await _tap(tester, find.byTooltip('Next search result'));
      expect(find.text('Match 2 / 2 loaded'), findsOneWidget);
      expect(find.text('Line 2 · Column 1'), findsOneWidget);
      await tester.tap(find.byTooltip('Next search result'));
      await tester.pump();
      expect(cursor.requests, [0, 1]);
      expect(find.byType(LinearProgressIndicator), findsOneWidget);
      cursor.pages[1].complete(
        _page(
          [_hit('src/b.dart', 1, stale: true), _hit('src/c.dart', 2)],
          4,
          done: true,
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Match 3 / 4 loaded'), findsOneWidget);
      expect(find.text('b.dart'), findsOneWidget);
      expect(
        find.textContaining('search result no longer matches'),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('workspace-search-located-line')),
        findsNothing,
      );
      await _tap(tester, find.byTooltip('Next search result'));
      expect(find.text('c.dart'), findsOneWidget);
      expect(find.text('Line 2 · Column 1'), findsOneWidget);
      expect(find.text('Match 4 / 4 loaded'), findsOneWidget);
      final next = find.byWidgetPredicate(
        (w) => w is IconButton && w.tooltip == 'Next search result',
      );
      expect(tester.widget<IconButton>(next).onPressed, isNull);
      await _tap(tester, find.byTooltip('Previous search result'));
      expect(find.text('Match 3 / 4 loaded'), findsOneWidget);
      expect(find.text('b.dart'), findsOneWidget);
      expect(host.fileReads, [
        'src/a.dart',
        'src/a.dart',
        'src/b.dart',
        'src/c.dart',
        'src/b.dart',
      ]);
      navigator.currentState!.pop();
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('workspace-content-match-position')),
        findsOneWidget,
      );
      expect(find.text('Match 3 / 4 loaded'), findsOneWidget);
      expect(cursor.cancelled, 1);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'narrow Explorer exposes actions, breadcrumbs and both edge back gestures',
    (tester) async {
      final host = _Host();
      final navigator = await _mount(tester, host, _browser);
      expect(find.text('Alera project').hitTestable(), findsOneWidget);
      expect(find.byKey(const ValueKey('directory-inline-name-filter')).hitTestable(), findsOneWidget);
      expect(find.text('Find file'), findsNothing);
      expect(find.text('Find text').hitTestable(), findsOneWidget);
      expect(find.text('New text file').hitTestable(), findsOneWidget);
      expect(find.text('Recoverable files'), findsNothing);
      await _tap(tester, find.byKey(const ValueKey('src')));
      await _tap(tester, find.byKey(const ValueKey('src/nested')));
      expect(find.byTooltip('/src/nested'), findsOneWidget);
      expect(host.directories.last, ('src/nested', false));
      expect(navigator.currentState!.canPop(), isTrue);
      await _edge(tester, right: true);
      expect(host.directories.last, ('src', false));
      expect(find.byType(WorkspaceDirectoryBrowserScreen), findsOneWidget);
      await _edge(tester);
      expect(host.directories.last, ('', false));
      await _tap(tester, find.byKey(const ValueKey('src')));
      await _tap(tester, find.byKey(const ValueKey('src/nested')));
      await _tap(
        tester,
        find.byKey(const ValueKey('mobile-folder-ancestor-src')),
      );
      expect(host.directories.last, ('src', false));
      await _tap(tester, find.byTooltip('Folder actions'));
      await _tap(tester, find.text('Show hidden files'));
      expect(host.directories.last, ('src', true));
      await _tap(tester, find.byKey(const ValueKey('mobile-folder-ancestor-')));
      expect(host.directories.last, ('', true));
      await _edge(tester);
      expect(find.text('Home'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'Quick Open hides stale matches during debounce and stays above keyboard',
    (tester) async {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetViewInsets);
      final pending =
          <String, Completer<List<MobileWorkspaceQuickOpenMatch>>>{};
      final stopped = <String>[];
      String? selected;
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: Builder(
              builder: (context) => TextButton(
                onPressed: () async {
                  selected = await showWorkspaceFilePickerSheet(
                    context,
                    start: () async => const MobileWorkspaceQuickOpenSession(
                      id: 'session',
                      indexedFileCount: 20,
                    ),
                    search: (_, query) {
                      if (query.isEmpty) {
                        return Future.value(const [
                          MobileWorkspaceQuickOpenMatch(
                            relativePath: 'initial.dart',
                            score: 1,
                          ),
                        ]);
                      }
                      return (pending[query] =
                              Completer<List<MobileWorkspaceQuickOpenMatch>>())
                          .future;
                    },
                    stop: (session) async {
                      stopped.add(session.id);
                    },
                  );
                },
                child: const Text('Open'),
              ),
            ),
          ),
        ),
      );
      await _tap(tester, find.text('Open'));
      expect(find.text('initial.dart').hitTestable(), findsOneWidget);
      final field = find.byType(TextField);
      await tester.enterText(field, 'old');
      await tester.pump(const Duration(milliseconds: 200));
      expect(find.text('initial.dart'), findsNothing);
      expect(pending.containsKey('old'), isTrue);
      await tester.enterText(field, 'new');
      await tester.pump();
      pending['old']!.complete(const [
        MobileWorkspaceQuickOpenMatch(relativePath: 'stale.dart', score: 1),
      ]);
      await tester.pump(const Duration(milliseconds: 200));
      expect(find.text('stale.dart'), findsNothing);
      expect(pending.containsKey('new'), isTrue);
      tester.view.viewInsets = const FakeViewPadding(bottom: 240);
      pending['new']!.complete(const [
        MobileWorkspaceQuickOpenMatch(relativePath: 'current.dart', score: 1),
      ]);
      await tester.pumpAndSettle();
      expect(find.byTooltip('Clear file search').hitTestable(), findsOneWidget);
      expect(find.text('current.dart').hitTestable(), findsOneWidget);
      expect(
        tester.getBottomRight(find.text('current.dart')).dy,
        lessThan(400),
      );
      await _tap(tester, find.text('current.dart'));
      expect(selected, 'current.dart');
      expect(stopped, ['session']);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('untracked file ignore review cancels, then refreshes Git status', (tester) async {
    final host = _Host()..ignoreSupported = true;
    await _mount(tester, host, _status);
    final untracked = find.byKey(const ValueKey(('changes', 'new.txt')));
    final menu = find.descendant(of: untracked, matching: find.byTooltip('Git staging actions'));
    await _tap(tester, menu);
    await _tap(tester, find.text('Add to .gitignore'));
    expect(find.text('Add to .gitignore?'), findsOneWidget);
    expect(find.textContaining('Rule: /new.txt'), findsOneWidget);
    await _tap(tester, find.text('Cancel'));
    expect(host.ignoredFiles, isEmpty);
    await _tap(tester, menu);
    await _tap(tester, find.text('Add to .gitignore'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Add rule'));
    expect(host.ignoreReviews, ['new.txt', 'new.txt']);
    expect(host.ignoredFiles, ['new.txt']);
    expect(untracked, findsNothing);
    expect(host.stages, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('ignore action rejects uncertain results and is hidden on old Host', (tester) async {
    final host = _Host()..ignoreSupported = true..ignoreFailure = true;
    await _mount(tester, host, _status);
    final untracked = find.byKey(const ValueKey(('changes', 'new.txt')));
    final menu = find.descendant(of: untracked, matching: find.byTooltip('Git staging actions'));
    await _tap(tester, menu);
    await _tap(tester, find.text('Add to .gitignore'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Add rule'));
    expect(host.ignoredFiles, ['new.txt']);
    expect(find.text('Ignore not confirmed. Refresh Git status before retrying.'), findsOneWidget);
    expect(untracked, findsOneWidget);
    expect(host.stages, isEmpty);
    host.ignoreSupported = false;
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpAndSettle();
    await _mount(tester, host, _status);
    expect(menu, findsNothing);
  });

  testWidgets(
    'source control direct controls and exact staged, unstaged and untracked patches',
    (tester) async {
      final host = _Host();
      final navigator = await _mount(tester, host, _status);
      final staged = find.byKey(const ValueKey(('staged', 'src/main.dart')));
      final changes = find.byKey(const ValueKey(('changes', 'src/main.dart')));
      final untracked = find.byKey(const ValueKey(('changes', 'new.txt')));
      await _tap(tester, staged);
      expect(host.areas.last, (
        'src/main.dart',
        MobileGitDiffArea.staged,
        false,
      ));
      expect(find.text('Staged'), findsOneWidget);
      await _tap(tester, find.byTooltip('Show full file'));
      expect(host.areas.last, (
        'src/main.dart',
        MobileGitDiffArea.staged,
        true,
      ));
      navigator.currentState!.pop();
      await tester.pumpAndSettle();
      await _tap(tester, changes);
      expect(host.areas.last, (
        'src/main.dart',
        MobileGitDiffArea.unstaged,
        false,
      ));
      navigator.currentState!.pop();
      await tester.pumpAndSettle();
      await _tap(tester, untracked);
      expect(host.areas.last, ('new.txt', MobileGitDiffArea.untracked, false));
      navigator.currentState!.pop();
      await tester.pumpAndSettle();
      await _tap(tester, find.byTooltip('Stage src/main.dart'));
      expect(find.text('Stage file changes?'), findsOneWidget);
      await _tap(tester, find.text('Cancel'));
      expect(host.stages, isEmpty);
      await _tap(tester, find.byTooltip('Unstage src/main.dart'));
      await _tap(tester, find.widgetWithText(FilledButton, 'Unstage'));
      expect(host.stages, [('src/main.dart', false)]);
      expect(host.combinedReads, 0);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'bad scoped reply never shows combined patch, old Host is labeled',
    (tester) async {
      final host = _Host()..wrongArea = true;
      final navigator = await _mount(tester, host, _status);
      final staged = find.byKey(const ValueKey(('staged', 'src/main.dart')));
      await _tap(tester, staged);
      expect(find.textContaining('Unable to load Git diff'), findsOneWidget);
      expect(find.byType(MobileGitPatchView), findsNothing);
      expect(host.combinedReads, 0);
      host.scoped = false;
      navigator.currentState!.pop();
      await tester.pumpAndSettle();
      final legacyNotice = find.textContaining(
        'This Host shows combined changes',
      );
      final scrollable = find
          .descendant(
            of: find.byType(ListView),
            matching: find.byType(Scrollable),
          )
          .first;
      tester.state<ScrollableState>(scrollable).position.jumpTo(0);
      await tester.pumpAndSettle();
      expect(legacyNotice.hitTestable(), findsOneWidget);
      expect(legacyNotice, findsOneWidget);
      await _tap(tester, staged);
      expect(host.combinedReads, 1);
      expect(find.text('Combined diff · HEAD vs working tree'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'selected Git files keep group and hidden choices; review and confirm one batch',
    (tester) async {
      final host = _Host();
      final navigator = await _mount(tester, host, _status);
      final changed = find.byKey(const ValueKey(('changes', 'src/main.dart')));
      await tester.ensureVisible(changed);
      await tester.pumpAndSettle();
      await tester.longPress(changed);
      await tester.pumpAndSettle();
      expect(find.text('1 selected'), findsOneWidget);
      expect(find.text('Stage 1 selected').hitTestable(), findsOneWidget);
      expect(
        find.byKey(const ValueKey(('staged', 'src/main.dart'))),
        findsNothing,
      );
      await _tap(tester, find.byTooltip('Review src/main.dart'));
      expect(host.areas.last, (
        'src/main.dart',
        MobileGitDiffArea.unstaged,
        false,
      ));
      navigator.currentState!.pop();
      await tester.pumpAndSettle();
      expect(find.text('1 selected'), findsOneWidget);
      final filter = find.widgetWithText(TextField, 'Filter changed files');
      await tester.enterText(filter, 'new.txt');
      await tester.pumpAndSettle();
      expect(find.textContaining('1 selected outside filter'), findsOneWidget);
      addTearDown(tester.view.resetViewInsets);
      tester.view.viewInsets = const FakeViewPadding(bottom: 240);
      await tester.pumpAndSettle();
      expect(find.text('Stage 1 selected').hitTestable(), findsOneWidget);
      expect(
        tester.getBottomRight(find.text('Stage 1 selected')).dy,
        lessThan(500),
      );
      await _tap(tester, find.text('Select visible'));
      tester.view.resetViewInsets();
      await tester.pumpAndSettle();
      expect(find.text('2 selected'), findsOneWidget);
      expect(find.text('Stage 2 selected').hitTestable(), findsOneWidget);
      expect(host.batches, isEmpty);
      await _tap(tester, find.text('Stage 2 selected'));
      expect(find.text('Stage selected files?'), findsOneWidget);
      expect(find.text('src/main.dart'), findsOneWidget);
      await _tap(tester, find.text('Cancel'));
      expect(host.batches, isEmpty);
      expect(find.text('2 selected'), findsOneWidget);
      await _tap(tester, find.text('Stage 2 selected'));
      host.batchGate = Completer<void>();
      await tester.tap(find.widgetWithText(FilledButton, 'Stage'));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      expect(host.batches, hasLength(1));
      expect(host.batches.single.$1, ['src/main.dart', 'new.txt']);
      expect(host.batches.single.$2, isTrue);
      expect(find.text('Staging selected files…'), findsOneWidget);
      await navigator.currentState!.maybePop();
      await tester.pump();
      expect(find.byType(WorkspaceGitStatusScreen), findsOneWidget);
      host.batchGate!.complete();
      await tester.pumpAndSettle();
      expect(find.text('2 files staged'), findsOneWidget);
      expect(find.text('2 selected'), findsNothing);
      expect(host.stages, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'staged selection supports group select all and edge back exits selection',
    (tester) async {
      final host = _Host();
      await _mount(tester, host, _status);
      await _tap(tester, find.byTooltip('Select staged files'));
      expect(find.text('0 selected'), findsOneWidget);
      await _tap(tester, find.text('Select visible'));
      expect(find.text('Unstage 1 selected'), findsOneWidget);
      await _edge(tester);
      expect(find.text('0 selected'), findsNothing);
      expect(find.byType(WorkspaceGitStatusScreen), findsOneWidget);
      expect(host.batches, isEmpty);
      await _tap(tester, find.byTooltip('Select staged files'));
      await _tap(tester, find.text('Select visible'));
      await _tap(tester, find.text('Unstage 1 selected'));
      await _tap(tester, find.widgetWithText(FilledButton, 'Unstage'));
      expect(host.batches, hasLength(1));
      expect(host.batches.single.$1, ['src/main.dart']);
      expect(host.batches.single.$2, isFalse);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('changed group membership rejects selected batch before write', (
    tester,
  ) async {
    final host = _Host();
    await _mount(tester, host, _status);
    await _tap(tester, find.byTooltip('Select changed files'));
    await _tap(tester, find.text('Select visible'));
    await _tap(tester, find.text('Stage 2 selected'));
    host.customChanges = const [
      MobileWorkspaceGitStatusEntry(
        relativePath: 'src/main.dart',
        status: 'modified',
        staged: true,
        unstaged: false,
      ),
      MobileWorkspaceGitStatusEntry(
        relativePath: 'new.txt',
        status: 'added',
        untracked: true,
        unstaged: true,
      ),
    ];
    await _tap(tester, find.widgetWithText(FilledButton, 'Stage'));
    expect(host.batches, isEmpty);
    expect(
      find.text('Selected changes have changed. No batch was sent.'),
      findsOneWidget,
    );
    expect(find.text('2 selected'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'unconfirmed batch is never retried and refresh clears old selection',
    (tester) async {
      final host = _Host()..batchFailed = true;
      await _mount(tester, host, _status);
      await _tap(tester, find.byTooltip('Select changed files'));
      await _tap(tester, find.text('Select visible'));
      await _tap(tester, find.text('Stage 2 selected'));
      await _tap(tester, find.widgetWithText(FilledButton, 'Stage'));
      expect(host.batches, hasLength(1));
      expect(find.textContaining('Batch not confirmed'), findsOneWidget);
      expect(find.text('2 selected'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('legacy Host retains individual staging without batch controls', (
    tester,
  ) async {
    final host = _Host()..batchSupported = false;
    await _mount(tester, host, _status);
    expect(find.byTooltip('Select staged files'), findsNothing);
    await _tap(tester, find.byTooltip('Unstage src/main.dart'));
    await _tap(tester, find.widgetWithText(FilledButton, 'Unstage'));
    expect(host.stages, [('src/main.dart', false)]);
    expect(host.batches, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('new content search stays busy when old request completes', (
    tester,
  ) async {
    final pending = <String, Completer<MobileWorkspaceContentSearchResult>>{};
    await tester.pumpWidget(
      MaterialApp(
        home: WorkspaceContentSearchScreen(
          search: (query, _) =>
              (pending[query] = Completer<MobileWorkspaceContentSearchResult>())
                  .future,
          openHit: (_) async {},
          quickOpen: () async {},
        ),
      ),
    );
    final field = find.byType(TextField);
    final submit = find.byTooltip('Search workspace');
    await tester.enterText(field, 'old');
    await tester.pump();
    await tester.tap(submit);
    await tester.pump();
    await tester.enterText(field, 'new');
    await tester.pump();
    await tester.tap(submit);
    await tester.pump();
    const empty = MobileWorkspaceContentSearchResult(
      items: [],
      scannedFiles: 2,
      skippedFiles: 0,
      limited: false,
    );
    pending['old']!.complete(empty);
    await tester.pump();
    final button = find.byWidgetPredicate(
      (widget) => widget is IconButton && widget.tooltip == 'Search workspace',
    );
    expect(tester.widget<IconButton>(button).onPressed, isNull);
    pending['new']!.complete(empty);
    await tester.pumpAndSettle();
    expect(tester.widget<IconButton>(button).onPressed, isNotNull);
    await _tap(tester, find.byTooltip('Clear text search'));
    expect(tester.widget<TextField>(field).controller!.text, isEmpty);
    expect(tester.takeException(), isNull);
  });
}
