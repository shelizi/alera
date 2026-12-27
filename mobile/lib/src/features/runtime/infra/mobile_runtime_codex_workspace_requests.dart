part of 'mobile_runtime_client.dart';

const Duration _workspaceQuickOpenIndexTimeout = Duration(minutes: 5);

mixin MobileRuntimeCodexWorkspaceRequests
    implements
        MobileWorkspaceGitCommitClient,
        MobileWorkspaceGitSyncClient,
        MobileWorkspaceGitStashClient,
        MobileWorkspaceGitStashPreviewClient,
        MobileWorkspaceGitStashManageClient,
        MobileWorkspaceGitBranchManageClient,
        MobileWorkspaceReadOnlyBranchClient,
        MobileWorkspaceGitBranchWorktreeClient,
        MobileWorkspaceGitBranchRemoteClient,
        MobileWorkspaceGitRemoteCheckoutClient,
        MobileWorkspaceGitFileHistoryClient,
        MobileWorkspaceGitFileCompareClient,
        MobileWorkspaceGitFileLatestClient,
        MobileWorkspaceGitBlameClient,
        MobileWorkspaceGitDiscardClient,
        MobileWorkspaceGitIgnoreClient,
        MobileWorkspaceGitStatusPreviewClient,
        MobileWorkspaceContentSearchClient,
        MobileWorkspaceContentOptionsClient,
        MobileWorkspaceFilenameCursorClient {
  Set<String> get runtimeCapabilities;
  final _gitListDelta = MobileGitListDeltaCache();
  final _gitDiffSnapshot = MobileGitDiffSnapshotCache();

  Future<Object?> request(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
    Duration? timeout,
  ]);

  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const <String, Object?>{},
    Duration? timeout,
  ]);

  @override
  bool get supportsWorkspaceGitBranchManage =>
      runtimeCapabilities.contains(mobileWorkspaceGitBranchManageCapability);

  bool get supportsWorkspaceGitIntegrate =>
      runtimeCapabilities.contains(mobileWorkspaceGitIntegrateCapability);

  bool get supportsWorkspaceGitCommitActions =>
      supportsWorkspaceGitIntegrate &&
      runtimeCapabilities.contains(mobileWorkspaceGitCommitActionsCapability);

  bool get supportsWorkspaceGitHistoryMutate =>
      supportsWorkspaceGitCommitActions &&
      runtimeCapabilities.contains(mobileWorkspaceGitHistoryMutateCapability);

  Future<MobileGitIntegrationState> loadWorkspaceGitTags(
    String workspaceId,
  ) async {
    if (!supportsWorkspaceGitCommitActions) {
      throw UnsupportedError('Update the paired Host for Git tags.');
    }
    final result = MobileGitIntegrationState.fromJson(
      await requestMap('mobile.workspaceGit.integrateState', {
        'workspaceId': workspaceId,
        'includeTags': true,
      }, const Duration(minutes: 2)),
    );
    if (result.workspaceId != workspaceId ||
        result.action != null ||
        result.preview != null ||
        result.tags == null) {
      throw StateError('Git tag catalog identity changed.');
    }
    return result;
  }

  Future<MobileGitIntegrationState> loadWorkspaceGitIntegration(
    String workspaceId, {
    String? relativePath,
  }) async {
    if (!supportsWorkspaceGitIntegrate) {
      throw UnsupportedError('Update the paired Host for Git integration.');
    }
    final result = MobileGitIntegrationState.fromJson(
      await requestMap('mobile.workspaceGit.integrateState', {
        'workspaceId': workspaceId,
        'relativePath': ?relativePath,
      }, const Duration(minutes: 2)),
    );
    if (result.workspaceId != workspaceId ||
        result.action != null ||
        result.preview?.path != relativePath) {
      throw StateError('Git integration identity changed.');
    }
    return result;
  }

  Future<MobileGitIntegrationState> integrateWorkspaceGit(
    MobileGitIntegrationState observed,
    MobileGitIntegrationAction action,
    Map<String, Object?> extra,
  ) async {
    if (!supportsWorkspaceGitIntegrate) {
      throw UnsupportedError('Update the paired Host for Git integration.');
    }
    if (const {
          MobileGitIntegrationAction.revert,
          MobileGitIntegrationAction.createBranchAtCommit,
          MobileGitIntegrationAction.createTag,
          MobileGitIntegrationAction.deleteTag,
        }.contains(action) &&
        !supportsWorkspaceGitCommitActions) {
      throw UnsupportedError('Update the paired Host for commit actions.');
    }
    if (const {
          MobileGitIntegrationAction.reset,
          MobileGitIntegrationAction.dropCommit,
          MobileGitIntegrationAction.mergeCommit,
          MobileGitIntegrationAction.rebaseCommit,
          MobileGitIntegrationAction.pushTag,
          MobileGitIntegrationAction.fetchTags,
        }.contains(action) &&
        !supportsWorkspaceGitHistoryMutate) {
      throw UnsupportedError(
        'Update the paired Host for extended Git history actions.',
      );
    }
    final result = MobileGitIntegrationState.fromJson(
      await requestMap(
        'mobile.workspaceGit.integrate',
        observed.request(action, extra),
        const Duration(minutes: 2),
      ),
    );
    if (!observed.sameWorkspace(result) ||
        result.action != action.name ||
        result.preview != null) {
      throw StateError(
        'Git integration not confirmed. Refresh before retrying.',
      );
    }
    if (const {
      MobileGitIntegrationAction.createBranchAtCommit,
      MobileGitIntegrationAction.createTag,
      MobileGitIntegrationAction.deleteTag,
    }.contains(action)) {
      final receipt = result.refReceipt;
      final deleting = action == MobileGitIntegrationAction.deleteTag;
      if (result.outcome != 'completed' ||
          receipt == null ||
          receipt.name != extra['name'] ||
          (deleting
              ? receipt.objectOid != extra['objectOid'] ||
                    receipt.targetOid != null
              : receipt.targetOid != extra['targetOid']) ||
          (action == MobileGitIntegrationAction.createBranchAtCommit &&
              receipt.objectOid != receipt.targetOid) ||
          (action != MobileGitIntegrationAction.createBranchAtCommit &&
              result.tags == null) ||
          result.snapshot.branch != observed.snapshot.branch ||
          result.snapshot.headOid != observed.snapshot.headOid ||
          result.snapshot.indexFingerprint !=
              observed.snapshot.indexFingerprint ||
          result.snapshot.state != observed.snapshot.state) {
        throw StateError(
          'Git ref mutation not confirmed. Refresh before retrying.',
        );
      }
    }
    if (action == MobileGitIntegrationAction.reset &&
        (result.outcome != 'completed' ||
            result.snapshot.headOid != extra['targetOid'] ||
            result.snapshot.state != 'clean' ||
            (extra['resetMode'] == 'soft' &&
                result.snapshot.indexFingerprint !=
                    observed.snapshot.indexFingerprint) ||
            (extra['resetMode'] == 'hard' && !result.snapshot.clean))) {
      throw StateError('Reset not confirmed. Refresh before retrying.');
    }
    if (action == MobileGitIntegrationAction.pushTag ||
        action == MobileGitIntegrationAction.fetchTags) {
      if (result.outcome != 'completed' ||
          result.tags == null ||
          result.remote != extra['remote'] ||
          result.tagName != extra['name'] ||
          result.tagObjectOid != extra['objectOid'] ||
          result.snapshot.headOid != observed.snapshot.headOid ||
          result.snapshot.indexFingerprint !=
              observed.snapshot.indexFingerprint ||
          result.snapshot.state != observed.snapshot.state) {
        throw StateError(
          'Tag transfer not confirmed. Refresh before retrying.',
        );
      }
    }
    return result;
  }

  @override
  Future<MobileLocalBranchCatalog> loadWorkspaceGitBranches(
    String workspaceId,
  ) async {
    if (!supportsWorkspaceGitBranchManage) {
      throw UnsupportedError('Update the paired Host for branch management.');
    }
    if (workspaceId.trim().isEmpty) {
      throw ArgumentError('Workspace ID required.');
    }
    try {
      if (runtimeCapabilities.contains(mobileGitListDeltaCapability)) {
        return await _gitListDelta.readBranches(
          workspaceId,
          (payload) => requestMap(
            'mobile.workspaceGit.branchList',
            payload,
            const Duration(minutes: 2),
          ),
        );
      }
      final result = MobileLocalBranchCatalog.fromJson(
        await requestMap('mobile.workspaceGit.branchList', {
          'workspaceId': workspaceId,
        }, const Duration(minutes: 2)),
      );
      if (result.workspaceId != workspaceId) {
        throw StateError('Branch catalog workspace changed.');
      }
      return result;
    } on StateError catch (error) {
      final unavailable = MobileGitBranchManagementState.fromHostState(error);
      if (unavailable != null) throw unavailable;
      rethrow;
    }
  }

  @override
  bool get supportsWorkspaceReadOnlyBranches =>
      supportsWorkspaceGitHistory && supportsWorkspaceGitBranchHistory;

  @override
  Future<List<MobileReadOnlyLocalBranch>> loadWorkspaceReadOnlyBranches(
    String workspaceId,
  ) async {
    if (!supportsWorkspaceReadOnlyBranches) {
      throw UnsupportedError('Update the paired Host for branch history.');
    }
    if (workspaceId.trim().isEmpty) {
      throw ArgumentError('Workspace ID required.');
    }
    // The commit page can be limited to one without limiting the local refs.
    return MobileReadOnlyLocalBranch.fromLocalHistory(
      await requestMap('mobile.workspaceGit.history', {
        'workspaceId': workspaceId,
        'branchScope': 'local',
        'limit': 1,
      }, const Duration(seconds: 15)),
    );
  }

  @override
  Future<MobileLocalBranchCatalog> mutateWorkspaceGitBranch(
    MobileLocalBranchCatalog observed,
    MobileLocalBranchAction action,
    MobileLocalBranch source, {
    String? newBranch,
  }) async {
    if (!supportsWorkspaceGitBranchManage) {
      throw UnsupportedError('Update the paired Host for branch management.');
    }
    final payload = observed.requestFor(action, source, newBranch: newBranch);
    final result = await requestMap(
      'mobile.workspaceGit.branchMutate',
      payload,
      const Duration(minutes: 2),
    );
    return observed.verifyReceipt(result, action, source, newBranch: newBranch);
  }

  Future<MobileGitCheckoutState> loadWorkspaceGitCheckoutState(
    String workspaceId,
  ) async {
    if (!runtimeCapabilities.contains(mobileWorkspaceGitCheckoutCapability)) {
      throw UnsupportedError('Update the paired Host for detached checkout.');
    }
    final result = MobileGitCheckoutState.fromJson(
      await requestMap('mobile.workspaceGit.checkoutState', {
        'workspaceId': workspaceId,
      }, const Duration(minutes: 2)),
    );
    if (result.workspaceId != workspaceId) {
      throw StateError('Checkout workspace changed.');
    }
    return result;
  }

  Future<MobileGitCheckoutState> applyWorkspaceGitCheckout(
    MobileGitCheckoutState observed,
    MobileGitCheckoutAction action,
    String oid, {
    String? newBranch,
  }) async {
    if (!runtimeCapabilities.contains(mobileWorkspaceGitCheckoutCapability)) {
      throw UnsupportedError('Update the paired Host for detached checkout.');
    }
    final payload = observed.request(action, oid, newBranch: newBranch);
    final result = await requestMap(
      'mobile.workspaceGit.checkoutApply',
      payload,
      const Duration(minutes: 2),
    );
    return observed.verifyReceipt(result, action, oid, newBranch: newBranch);
  }

  @override
  bool get supportsWorkspaceGitBranchRemote =>
      supportsWorkspaceGitBranchManage &&
      runtimeCapabilities.contains(mobileWorkspaceGitBranchRemoteCapability);

  @override
  bool get supportsWorkspaceGitRemoteCheckout =>
      supportsWorkspaceGitBranchManage &&
      runtimeCapabilities.contains(mobileWorkspaceGitRemoteCheckoutCapability);

  @override
  Future<MobileGitRemoteCheckoutReview> reviewWorkspaceGitRemoteCheckout(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
  ) async {
    if (!supportsWorkspaceGitRemoteCheckout) {
      throw UnsupportedError('Update the paired Host for remote checkout.');
    }
    return MobileGitRemoteCheckoutReview.fromJson(
      await requestMap(
        'mobile.workspaceGit.remoteCheckoutReview',
        MobileGitRemoteCheckoutReview.request(observed, source),
        const Duration(minutes: 2),
      ),
      observed,
      source,
    );
  }

  @override
  Future<WorkspaceSummary> checkoutWorkspaceGitRemoteBranch(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
    MobileGitRemoteCheckoutReview review,
  ) async {
    if (!supportsWorkspaceGitRemoteCheckout) {
      throw UnsupportedError('Update the paired Host for remote checkout.');
    }
    MobileGitRemoteCheckoutReview.fromJson(review.plan, observed, source);
    return review.verifyReceipt(
      await requestMap('mobile.workspace.checkoutRemoteBranch', {
        'plan': review.plan,
        'confirmed': true,
      }, const Duration(minutes: 5)),
    );
  }

  @override
  Future<MobileGitBranchRemoteReview> reviewWorkspaceGitBranchRemote(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
    MobileGitBranchRemoteAction action,
  ) async {
    if (!supportsWorkspaceGitBranchRemote) {
      throw UnsupportedError(
        'Update the paired Host for branch remote actions.',
      );
    }
    final payload = MobileGitBranchRemoteReview.request(
      observed,
      source,
      action,
    );
    return MobileGitBranchRemoteReview.fromJson(
      await requestMap(
        'mobile.workspaceGit.branchRemoteReview',
        payload,
        const Duration(minutes: 2),
      ),
      observed,
      source,
      action,
    );
  }

  @override
  Future<String?> applyWorkspaceGitBranchRemote(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch source,
    MobileGitBranchRemoteAction action,
    MobileGitBranchRemoteReview review,
  ) async {
    if (!supportsWorkspaceGitBranchRemote) {
      throw UnsupportedError(
        'Update the paired Host for branch remote actions.',
      );
    }
    final payload = MobileGitBranchRemoteReview.request(
      observed,
      source,
      action,
    );
    MobileGitBranchRemoteReview.fromJson(review.plan, observed, source, action);
    final receipt = await requestMap('mobile.workspaceGit.branchRemoteApply', {
      ...payload,
      'plan': review.plan,
      'confirmed': true,
    }, const Duration(minutes: 5));
    return review.verifyReceipt(receipt);
  }

  @override
  Future<WorkspaceSummary> resolveWorkspaceGitBranchWorktree(
    MobileLocalBranchCatalog observed,
    MobileLocalBranch branch,
  ) async {
    final id = branch.workspaceId;
    if (!supportsWorkspaceGitBranchManage ||
        id == null ||
        id == observed.workspaceId ||
        branch.remote ||
        observed.find(branch.name)?.matches(branch) != true) {
      throw ArgumentError('Select the reviewed registered worktree.');
    }
    final result = await requestMap('mobile.workspaceGit.branchWorkspace', {
      'workspaceId': observed.workspaceId,
      'expectedProjectId': observed.projectId,
      'expectedInstanceId': observed.instanceId,
      'expectedBranch': observed.branch,
      'expectedHeadOid': observed.headOid,
      'sourceBranch': branch.name,
      'sourceOid': branch.oid,
      'destinationWorkspaceId': id,
    }, const Duration(minutes: 2));
    final destination = WorkspaceSummary.fromJson(
      asJsonMap(result['workspace']),
    );
    if (result['sourceWorkspaceId'] != observed.workspaceId ||
        result['sourceOid'] != branch.oid ||
        destination.id != id ||
        destination.projectId != observed.projectId ||
        destination.branch != branch.name ||
        destination.isArchived ||
        destination.status != 'active' ||
        destination.path.isEmpty) {
      throw StateError('Host did not confirm the selected worktree.');
    }
    return destination;
  }

  bool get supportsCodexWorkspaceFiles =>
      runtimeCapabilities.contains(mobileCodexWorkspaceFilesCapability);

  @override
  bool get supportsWorkspaceFilenameCursor =>
      supportsWorkspaceDirectoryBrowse &&
      runtimeCapabilities.contains(mobileWorkspaceFilenameCursorCapability);

  @override
  bool get supportsWorkspaceFilenameRefresh =>
      supportsWorkspaceFilenameCursor &&
      runtimeCapabilities.contains(mobileWorkspaceFilenameRefreshCapability);

  void _requireFilenameCursor() {
    if (!supportsWorkspaceFilenameCursor) {
      throw UnsupportedError('Update the paired runtime for paged filename search.');
    }
  }

  @override
  Future<MobileWorkspaceFilenameCursorPage> startWorkspaceFilenameCursor({
    required String workspaceId,
    required String query,
    required bool showHidden,
    bool fresh = false,
  }) async {
    _requireFilenameCursor();
    if (fresh && !supportsWorkspaceFilenameRefresh) {
      throw UnsupportedError('The paired runtime cannot refresh filename snapshots.');
    }
    if (workspaceId.isEmpty || !validMobileFilenameCursorQuery(query)) {
      throw ArgumentError('Invalid filename search scope');
    }
    final payload = await requestMap('mobile.workspaceFilename.start', {
      'workspaceId': workspaceId,
      'query': query,
      'showHidden': showHidden,
      if (fresh) 'fresh': true,
    }, const Duration(seconds: 30));
    try {
      final page = MobileWorkspaceFilenameCursorPage.fromJson(payload);
      if (page.workspaceId != workspaceId || page.query != query ||
          page.showHidden != showHidden || page.page != 0 ||
          (fresh && payload['fresh'] != true)) {
        throw const FormatException('Filename search identity mismatch');
      }
      return page;
    } on FormatException {
      final id = payload['sessionId'];
      if (id is String && RegExp(r'^[0-9a-f-]{36}$').hasMatch(id)) {
        try {
          await cancelWorkspaceFilenameCursor(id);
        } on Object {
          // A disconnect or server-side expiry releases the cursor.
        }
      }
      rethrow;
    }
  }

  @override
  Future<MobileWorkspaceFilenameCursorPage> nextWorkspaceFilenameCursor(
    MobileWorkspaceFilenameCursorPage previous,
  ) async {
    _requireFilenameCursor();
    if (!previous.hasMore || previous.page >= 0xfffffffe) {
      throw StateError('Filename search has no next page');
    }
    final page = MobileWorkspaceFilenameCursorPage.fromJson(
      await requestMap('mobile.workspaceFilename.next', {
        'workspaceId': previous.workspaceId,
        'sessionId': previous.sessionId,
        'page': previous.page + 1,
      }, const Duration(seconds: 30)),
    );
    if (page.sessionId != previous.sessionId ||
        page.workspaceId != previous.workspaceId ||
        page.query != previous.query ||
        page.showHidden != previous.showHidden ||
        page.page != previous.page + 1 ||
        page.scannedDirectories < previous.scannedDirectories ||
        page.scannedEntries < previous.scannedEntries) {
      throw const FormatException('Filename search page identity mismatch');
    }
    return page;
  }

  @override
  Future<void> cancelWorkspaceFilenameCursor(String sessionId) async {
    _requireFilenameCursor();
    final payload = await requestMap('mobile.workspaceFilename.cancel', {
      'sessionId': sessionId,
    }, const Duration(seconds: 10));
    if (payload['sessionId'] != sessionId || payload['cancelled'] != true) {
      throw const FormatException('Filename search cancellation not acknowledged');
    }
  }

  @override
  bool get supportsWorkspaceContentSearch =>
      supportsCodexWorkspaceFiles &&
      runtimeCapabilities.contains(mobileWorkspaceContentSearchCapability);

  @override
  bool get supportsWorkspaceContentCursor =>
      supportsWorkspaceContentSearch &&
      runtimeCapabilities.contains(mobileWorkspaceContentCursorCapability);

  @override
  bool get supportsWorkspaceContentOptions =>
      supportsWorkspaceContentCursor &&
      runtimeCapabilities.contains(mobileWorkspaceContentOptionsCapability);

  void _requireContentCursor() {
    if (!supportsWorkspaceContentCursor) {
      throw UnsupportedError(
        'Update the paired runtime for paged content search.',
      );
    }
  }

  @override
  Future<MobileWorkspaceContentCursorSession> startWorkspaceContentCursor({
    required String workspaceId,
    required String query,
    bool caseSensitive = false,
  }) => _startContentCursor(
    workspaceId: workspaceId,
    query: query,
    caseSensitive: caseSensitive,
  );

  @override
  Future<MobileWorkspaceContentCursorSession> startWorkspaceContentWithOptions({
    required String workspaceId,
    required String query,
    required MobileWorkspaceContentSearchOptions options,
    bool caseSensitive = false,
  }) async {
    if (!supportsWorkspaceContentOptions) {
      throw UnsupportedError('Update the paired runtime for advanced search.');
    }
    if (!options.validPaths) {
      throw ArgumentError('Invalid path filter length or characters');
    }
    return _startContentCursor(
      workspaceId: workspaceId,
      query: query,
      caseSensitive: caseSensitive,
      options: options,
    );
  }

  Future<MobileWorkspaceContentCursorSession> _startContentCursor({
    required String workspaceId,
    required String query,
    required bool caseSensitive,
    MobileWorkspaceContentSearchOptions? options,
  }) async {
    _requireContentCursor();
    if (query.isEmpty ||
        query.length > 256 ||
        query.contains('\n') ||
        query.contains('\r') ||
        query.contains('\u0000')) {
      throw ArgumentError.value(query.length, 'query length');
    }
    final payload = await requestMap('mobile.workspaceContent.start', {
      'workspaceId': workspaceId,
      'query': query,
      'caseSensitive': caseSensitive,
      if (options != null) 'options': options.toJson(),
    }, const Duration(seconds: 30));
    if (payload['workspaceId'] != workspaceId ||
        payload['query'] != query ||
        payload['caseSensitive'] != caseSensitive ||
        (options != null && !options.matchesEcho(payload['options']))) {
      if (options != null && payload['workspaceId'] == workspaceId) {
        try {
          await cancelWorkspaceContentCursor(
            MobileWorkspaceContentCursorSession.fromJson(payload),
          );
        } on Object {
          // Disconnect or expiry cleans up a failed cancellation.
        }
      }
      throw const FormatException('Workspace search cursor identity mismatch');
    }
    return MobileWorkspaceContentCursorSession.fromJson(payload);
  }

  @override
  Future<MobileWorkspaceContentCursorPage> nextWorkspaceContentCursor(
    MobileWorkspaceContentCursorSession session,
    int page,
  ) async {
    _requireContentCursor();
    if (page < 0 || page > 30000 + maxMobileWorkspaceContentCursorMatches) {
      throw ArgumentError.value(page, 'page');
    }
    final payload = await requestMap('mobile.workspaceContent.next', {
      'sessionId': session.id,
      'workspaceId': session.workspaceId,
      'page': page,
    }, const Duration(seconds: 30));
    if (payload['sessionId'] != session.id ||
        payload['workspaceId'] != session.workspaceId ||
        payload['page'] != page) {
      throw const FormatException('Workspace search page identity mismatch');
    }
    return MobileWorkspaceContentCursorPage.fromJson(payload);
  }

  @override
  Future<void> cancelWorkspaceContentCursor(
    MobileWorkspaceContentCursorSession session,
  ) async {
    _requireContentCursor();
    final payload = await requestMap('mobile.workspaceContent.cancel', {
      'sessionId': session.id,
    }, const Duration(seconds: 10));
    if (payload['sessionId'] != session.id || payload['cancelled'] != true) {
      throw const FormatException(
        'Workspace search cancellation not acknowledged',
      );
    }
  }

  @override
  Future<MobileWorkspaceContentSearchResult> searchWorkspaceContent({
    required String workspaceId,
    required String query,
    bool caseSensitive = false,
  }) async {
    if (!supportsWorkspaceContentSearch) {
      throw UnsupportedError('Update the paired runtime for content search.');
    }
    if (query.isEmpty ||
        query.length > 256 ||
        query.contains('\n') ||
        query.contains('\r') ||
        query.contains('\u0000')) {
      throw ArgumentError.value(query.length, 'query length');
    }
    final payload = await requestMap('mobile.workspaceContent.search', {
      'workspaceId': workspaceId,
      'query': query,
      'caseSensitive': caseSensitive,
    }, const Duration(seconds: 45));
    if (payload['workspaceId'] != workspaceId ||
        payload['query'] != query ||
        payload['caseSensitive'] != caseSensitive) {
      throw const FormatException(
        'Workspace search response identity mismatch',
      );
    }
    return MobileWorkspaceContentSearchResult.fromJson(payload);
  }

  bool get supportsWorkspaceDirectoryBrowse =>
      runtimeCapabilities.contains(mobileWorkspaceDirectoryBrowseCapability);

  bool get supportsWorkspaceDirectoryView =>
      supportsWorkspaceDirectoryBrowse &&
      runtimeCapabilities.contains(mobileWorkspaceDirectoryViewCapability);

  bool get supportsWorkspaceImagePreview =>
      supportsWorkspaceDirectoryBrowse &&
      runtimeCapabilities.contains(mobileWorkspaceImagePreviewCapability);

  bool get supportsWorkspaceMediaPreview =>
      supportsWorkspaceDirectoryBrowse &&
      runtimeCapabilities.contains(mobileWorkspaceMediaPreviewCapability);

  bool get supportsWorkspaceTextEdit =>
      runtimeCapabilities.contains(mobileWorkspaceTextEditCapability);

  bool get supportsWorkspaceTextCreate =>
      runtimeCapabilities.contains(mobileWorkspaceTextCreateCapability);

  bool get supportsWorkspaceDirectoryCreate =>
      runtimeCapabilities.contains(mobileWorkspaceDirectoryCreateCapability);

  Future<String> createWorkspaceDirectory({
    required String workspaceId,
    required String relativeDirectory,
    required String name,
  }) async {
    if (!supportsWorkspaceDirectoryCreate) {
      throw UnsupportedError('Update the paired runtime to create folders.');
    }
    if (utf8.encode(relativeDirectory).length > 4096 ||
        name.isEmpty ||
        utf8.encode(name).length > 255) {
      throw ArgumentError('Invalid directory path or name length.');
    }
    final response = await requestMap(
      'mobile.workspaceDirectory.create',
      <String, Object?>{
        'workspaceId': workspaceId,
        'relativeDirectory': relativeDirectory,
        'name': name,
      },
      const Duration(seconds: 30),
    );
    return response.requiredString('relativePath');
  }

  bool get supportsWorkspaceDirectoryCopy =>
      runtimeCapabilities.contains(mobileWorkspaceDirectoryCopyCapability);

  Future<MobileWorkspaceDirectoryRelocationReview>
  selectWorkspaceDirectoryCopy({
    required String workspaceId,
    required String relativePath,
  }) async {
    if (!supportsWorkspaceDirectoryCopy) {
      throw UnsupportedError('Update the paired Host for folder copy.');
    }
    final source = MobileWorkspaceDirectoryRelocationReview.fromJson(
      await requestMap('mobile.workspaceDirectory.copySelect', {
        'workspaceId': workspaceId,
        'relativePath': relativePath,
      }, const Duration(minutes: 2)),
    );
    if (source.workspaceId != workspaceId ||
        source.relativePath != relativePath ||
        source.destination.isNotEmpty ||
        source.totalBytes == null) {
      throw StateError('Host did not select the requested folder.');
    }
    return source;
  }

  Future<MobileWorkspaceDirectoryRelocationReview>
  reviewWorkspaceDirectoryCopy({
    required MobileWorkspaceDirectoryRelocationReview source,
    required String destinationDirectory,
    required String newName,
  }) async {
    if (!supportsWorkspaceDirectoryCopy) {
      throw UnsupportedError('Update the paired Host for folder copy.');
    }
    if (source.destination.isNotEmpty ||
        source.totalBytes == null ||
        newName.isEmpty ||
        newName.contains('/') ||
        newName.contains('\\') ||
        utf8.encode(newName).length > 255) {
      throw ArgumentError('Choose a single folder name.');
    }
    final destination = destinationDirectory.isEmpty
        ? newName
        : '$destinationDirectory/$newName';
    final folded = destination.toLowerCase();
    final original = source.relativePath.toLowerCase();
    if (folded == original || folded.startsWith('$original/')) {
      throw ArgumentError('Choose a different folder outside the source.');
    }
    final review = MobileWorkspaceDirectoryRelocationReview.fromJson(
      await requestMap('mobile.workspaceDirectory.copyReview', {
        'workspaceId': source.workspaceId,
        'relativePath': source.relativePath,
        'destinationDirectory': destinationDirectory,
        'newName': newName,
        'sourceToken': source.token,
      }, const Duration(minutes: 2)),
    );
    if (review.workspaceId != source.workspaceId ||
        review.relativePath != source.relativePath ||
        review.destination != destination ||
        review.entryCount != source.entryCount ||
        review.totalBytes != source.totalBytes) {
      throw StateError('Host did not review the selected folder copy.');
    }
    return review;
  }

  Future<String> copyWorkspaceDirectory(
    MobileWorkspaceDirectoryRelocationReview review,
  ) async {
    if (!supportsWorkspaceDirectoryCopy) {
      throw UnsupportedError('Update the paired Host for folder copy.');
    }
    final target = review.destination.toLowerCase();
    final original = review.relativePath.toLowerCase();
    if (review.totalBytes == null ||
        target.isEmpty ||
        target == original ||
        target.startsWith('$original/')) {
      throw ArgumentError('Invalid reviewed folder copy.');
    }
    final slash = review.destination.lastIndexOf('/');
    final response = await requestMap('mobile.workspaceDirectory.copy', {
      'workspaceId': review.workspaceId,
      'relativePath': review.relativePath,
      'destinationDirectory': slash < 0
          ? ''
          : review.destination.substring(0, slash),
      'newName': review.destination.split('/').last,
      'expectedToken': review.token,
      'confirmed': true,
    }, const Duration(minutes: 2));
    if (response['workspaceId'] != review.workspaceId ||
        response['relativePath'] != review.relativePath ||
        response['destination'] != review.destination ||
        response['token'] != review.token ||
        response['copied'] != true) {
      throw StateError('Host did not confirm the selected folder copy.');
    }
    return review.destination;
  }

  bool get supportsWorkspaceDirectoryRelocate =>
      runtimeCapabilities.contains(mobileWorkspaceDirectoryRelocateCapability);

  Future<MobileWorkspaceDirectoryRelocationReview>
  selectWorkspaceDirectoryRelocation({
    required String workspaceId,
    required String relativePath,
  }) async {
    if (!supportsWorkspaceDirectoryRelocate) {
      throw UnsupportedError('Update the paired Host for folder relocation.');
    }
    final source = MobileWorkspaceDirectoryRelocationReview.fromJson(
      await requestMap('mobile.workspaceDirectory.relocateSelect', {
        'workspaceId': workspaceId,
        'relativePath': relativePath,
      }, const Duration(minutes: 2)),
    );
    if (source.workspaceId != workspaceId ||
        source.relativePath != relativePath ||
        source.destination.isNotEmpty) {
      throw StateError('Host did not select the requested folder.');
    }
    return source;
  }

  Future<MobileWorkspaceDirectoryRelocationReview>
  reviewWorkspaceDirectoryRelocation({
    required MobileWorkspaceDirectoryRelocationReview source,
    required String destinationDirectory,
    required String newName,
  }) async {
    if (!supportsWorkspaceDirectoryRelocate) {
      throw UnsupportedError('Update the paired Host for folder relocation.');
    }
    if (source.destination.isNotEmpty ||
        newName.isEmpty ||
        newName.contains('/') ||
        newName.contains('\\') ||
        utf8.encode(newName).length > 255) {
      throw ArgumentError('Choose a single folder name.');
    }
    final destination = destinationDirectory.isEmpty
        ? newName
        : '$destinationDirectory/$newName';
    final folded = destination.toLowerCase();
    final original = source.relativePath.toLowerCase();
    if (folded == original || folded.startsWith('$original/')) {
      throw ArgumentError('Choose a different folder outside the source.');
    }
    final review = MobileWorkspaceDirectoryRelocationReview.fromJson(
      await requestMap('mobile.workspaceDirectory.relocateReview', {
        'workspaceId': source.workspaceId,
        'relativePath': source.relativePath,
        'destinationDirectory': destinationDirectory,
        'newName': newName,
        'sourceToken': source.token,
      }, const Duration(minutes: 2)),
    );
    if (review.workspaceId != source.workspaceId ||
        review.relativePath != source.relativePath ||
        review.destination != destination ||
        review.entryCount != source.entryCount) {
      throw StateError('Host did not review the selected folder relocation.');
    }
    return review;
  }

  Future<String> relocateWorkspaceDirectory(
    MobileWorkspaceDirectoryRelocationReview review,
  ) async {
    if (!supportsWorkspaceDirectoryRelocate) {
      throw UnsupportedError('Update the paired Host for folder relocation.');
    }
    final target = review.destination.toLowerCase();
    final original = review.relativePath.toLowerCase();
    if (target.isEmpty ||
        target == original ||
        target.startsWith('$original/')) {
      throw ArgumentError('Invalid reviewed folder relocation.');
    }
    final slash = review.destination.lastIndexOf('/');
    final response = await requestMap('mobile.workspaceDirectory.relocate', {
      'workspaceId': review.workspaceId,
      'relativePath': review.relativePath,
      'destinationDirectory': slash < 0
          ? ''
          : review.destination.substring(0, slash),
      'newName': review.destination.split('/').last,
      'expectedToken': review.token,
      'confirmed': true,
    }, const Duration(minutes: 2));
    if (response['workspaceId'] != review.workspaceId ||
        response['relativePath'] != review.relativePath ||
        response['destination'] != review.destination ||
        response['token'] != review.token ||
        response['relocated'] != true) {
      throw StateError('Host did not confirm the selected folder relocation.');
    }
    return review.destination;
  }

  bool get supportsWorkspaceRegularCopy =>
      runtimeCapabilities.contains(mobileWorkspaceRegularCopyCapability);

  Future<MobileWorkspaceRegularMoveSource> selectWorkspaceRegularCopy({
    required String workspaceId,
    required String relativePath,
  }) async {
    if (!supportsWorkspaceRegularCopy) {
      throw UnsupportedError('Update the paired Host for regular file copy.');
    }
    final source = MobileWorkspaceRegularMoveSource.fromJson(
      await requestMap('mobile.workspaceFile.copySelect', {
        'workspaceId': workspaceId,
        'relativePath': relativePath,
      }, const Duration(minutes: 2)),
    );
    if (source.workspaceId != workspaceId ||
        source.relativePath != relativePath) {
      throw StateError('Host did not select the requested file.');
    }
    return source;
  }

  Future<MobileWorkspaceRegularRenameReview> reviewWorkspaceRegularCopy({
    required MobileWorkspaceRegularMoveSource source,
    required String destinationDirectory,
    required String newName,
  }) async {
    if (!supportsWorkspaceRegularCopy) {
      throw UnsupportedError('Update the paired Host for regular file copy.');
    }
    if (newName.isEmpty ||
        newName.contains('/') ||
        newName.contains('\\') ||
        utf8.encode(newName).length > 255) {
      throw ArgumentError('Choose a single filename.');
    }
    final destination = destinationDirectory.isEmpty
        ? newName
        : '$destinationDirectory/$newName';
    if (destination.toLowerCase() == source.relativePath.toLowerCase()) {
      throw ArgumentError('Choose a different file.');
    }
    final review = MobileWorkspaceRegularRenameReview.fromJson(
      await requestMap('mobile.workspaceFile.copyReview', {
        'workspaceId': source.workspaceId,
        'relativePath': source.relativePath,
        'destinationDirectory': destinationDirectory,
        'newName': newName,
        'sourceToken': source.token,
      }, const Duration(minutes: 2)),
    );
    if (review.workspaceId != source.workspaceId ||
        review.relativePath != source.relativePath ||
        review.destination != destination ||
        review.sizeBytes != source.sizeBytes) {
      throw StateError('Host did not review the selected copy.');
    }
    return review;
  }

  Future<String> copyWorkspaceRegularFile(
    MobileWorkspaceRegularRenameReview review,
  ) async {
    if (!supportsWorkspaceRegularCopy) {
      throw UnsupportedError('Update the paired Host for regular file copy.');
    }
    final slash = review.destination.lastIndexOf('/');
    if (review.destination.toLowerCase() == review.relativePath.toLowerCase()) {
      throw ArgumentError('Invalid reviewed copy.');
    }
    final response = await requestMap('mobile.workspaceFile.copyRegular', {
      'workspaceId': review.workspaceId,
      'relativePath': review.relativePath,
      'destinationDirectory': slash < 0
          ? ''
          : review.destination.substring(0, slash),
      'newName': review.destination.split('/').last,
      'expectedToken': review.token,
      'confirmed': true,
    }, const Duration(minutes: 2));
    if (response['workspaceId'] != review.workspaceId ||
        response['relativePath'] != review.relativePath ||
        response['destination'] != review.destination ||
        response['token'] != review.token ||
        response['copied'] != true) {
      throw StateError('Host did not confirm the selected copy.');
    }
    return review.destination;
  }

  bool get supportsWorkspaceRegularMove =>
      runtimeCapabilities.contains(mobileWorkspaceRegularMoveCapability);

  Future<MobileWorkspaceRegularMoveSource> selectWorkspaceRegularMove({
    required String workspaceId,
    required String relativePath,
  }) async {
    if (!supportsWorkspaceRegularMove) {
      throw UnsupportedError('Update the paired Host for regular file move.');
    }
    final source = MobileWorkspaceRegularMoveSource.fromJson(
      await requestMap('mobile.workspaceFile.moveSelect', {
        'workspaceId': workspaceId,
        'relativePath': relativePath,
      }, const Duration(minutes: 2)),
    );
    if (source.workspaceId != workspaceId ||
        source.relativePath != relativePath) {
      throw StateError('Host did not select the requested file.');
    }
    return source;
  }

  Future<MobileWorkspaceRegularRenameReview> reviewWorkspaceRegularMove({
    required MobileWorkspaceRegularMoveSource source,
    required String destinationDirectory,
  }) async {
    if (!supportsWorkspaceRegularMove) {
      throw UnsupportedError('Update the paired Host for regular file move.');
    }
    final name = source.relativePath.split('/').last;
    final destination = destinationDirectory.isEmpty
        ? name
        : '$destinationDirectory/$name';
    if (destination.toLowerCase() == source.relativePath.toLowerCase()) {
      throw ArgumentError('Choose a different folder.');
    }
    final review = MobileWorkspaceRegularRenameReview.fromJson(
      await requestMap('mobile.workspaceFile.moveReview', {
        'workspaceId': source.workspaceId,
        'relativePath': source.relativePath,
        'destinationDirectory': destinationDirectory,
        'sourceToken': source.token,
      }, const Duration(minutes: 2)),
    );
    if (review.workspaceId != source.workspaceId ||
        review.relativePath != source.relativePath ||
        review.destination != destination ||
        review.sizeBytes != source.sizeBytes) {
      throw StateError('Host did not review the selected move.');
    }
    return review;
  }

  Future<String> moveWorkspaceRegularFile(
    MobileWorkspaceRegularRenameReview review,
  ) async {
    if (!supportsWorkspaceRegularMove) {
      throw UnsupportedError('Update the paired Host for regular file move.');
    }
    final slash = review.destination.lastIndexOf('/');
    if (review.destination.split('/').last !=
            review.relativePath.split('/').last ||
        review.destination.toLowerCase() == review.relativePath.toLowerCase()) {
      throw ArgumentError('Invalid reviewed move.');
    }
    final response = await requestMap('mobile.workspaceFile.moveRegular', {
      'workspaceId': review.workspaceId,
      'relativePath': review.relativePath,
      'destinationDirectory': slash < 0
          ? ''
          : review.destination.substring(0, slash),
      'expectedToken': review.token,
      'confirmed': true,
    }, const Duration(minutes: 2));
    if (response['workspaceId'] != review.workspaceId ||
        response['relativePath'] != review.relativePath ||
        response['destination'] != review.destination ||
        response['token'] != review.token ||
        response['moved'] != true) {
      throw StateError('Host did not confirm the selected move.');
    }
    return review.destination;
  }

  bool get supportsWorkspaceRegularRename =>
      runtimeCapabilities.contains(mobileWorkspaceRegularRenameCapability);

  Future<MobileWorkspaceRegularRenameReview> reviewWorkspaceRegularRename({
    required String workspaceId,
    required String relativePath,
    required String newName,
  }) async {
    if (!supportsWorkspaceRegularRename) {
      throw UnsupportedError('Update the paired Host for regular file rename.');
    }
    if (newName.isEmpty ||
        newName.contains('/') ||
        newName.contains('\\') ||
        utf8.encode(newName).length > 255) {
      throw ArgumentError('Choose a single filename.');
    }
    final review = MobileWorkspaceRegularRenameReview.fromJson(
      await requestMap('mobile.workspaceFile.renameReview', {
        'workspaceId': workspaceId,
        'relativePath': relativePath,
        'newName': newName,
      }, const Duration(minutes: 2)),
    );
    final slash = relativePath.lastIndexOf('/');
    final expected = slash < 0
        ? newName
        : '${relativePath.substring(0, slash + 1)}$newName';
    if (review.workspaceId != workspaceId ||
        review.relativePath != relativePath ||
        review.destination != expected) {
      throw StateError(
        'Host did not review the selected file and destination.',
      );
    }
    return review;
  }

  Future<String> renameWorkspaceRegularFile(
    MobileWorkspaceRegularRenameReview review,
  ) async {
    if (!supportsWorkspaceRegularRename) {
      throw UnsupportedError('Update the paired Host for regular file rename.');
    }
    final response = await requestMap('mobile.workspaceFile.renameRegular', {
      'workspaceId': review.workspaceId,
      'relativePath': review.relativePath,
      'newName': review.destination.split('/').last,
      'expectedToken': review.token,
      'confirmed': true,
    }, const Duration(minutes: 2));
    if (response['workspaceId'] != review.workspaceId ||
        response['relativePath'] != review.relativePath ||
        response['destination'] != review.destination ||
        response['token'] != review.token ||
        response['renamed'] != true) {
      throw StateError('Host did not confirm the selected rename.');
    }
    return review.destination;
  }

  bool get supportsWorkspaceTextRename =>
      runtimeCapabilities.contains(mobileWorkspaceTextRenameCapability);

  bool get supportsWorkspaceTextMove =>
      runtimeCapabilities.contains(mobileWorkspaceTextMoveCapability);

  Future<String> moveWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String destinationDirectory,
    required String expectedSha256,
  }) async {
    if (!supportsWorkspaceTextMove) {
      throw UnsupportedError('Update the paired runtime to move text files.');
    }
    final response = await requestMap(
      'mobile.workspaceFile.move',
      <String, Object?>{
        'workspaceId': workspaceId,
        'relativePath': relativePath,
        'destinationDirectory': destinationDirectory,
        'expectedSha256': expectedSha256,
      },
      const Duration(seconds: 30),
    );
    return response.requiredString('relativePath');
  }

  bool get supportsWorkspaceNativeTrash =>
      runtimeCapabilities.contains(mobileWorkspaceNativeTrashCapability);

  bool get supportsWorkspaceCrossVolumeTrash =>
      supportsWorkspaceNativeTrash &&
      runtimeCapabilities.contains(mobileWorkspaceCrossVolumeTrashCapability);

  Future<MobileWorkspaceNativeTrashReview> reviewWorkspaceNativeTrash({
    required String workspaceId,
    required String relativePath,
    required bool isDirectory,
  }) async {
    if (!supportsWorkspaceNativeTrash) {
      throw UnsupportedError('Update the paired Host for native recovery.');
    }
    final review = MobileWorkspaceNativeTrashReview.fromJson(
      await requestMap('mobile.workspaceRecovery.review', {
        'workspaceId': workspaceId,
        'relativePath': relativePath,
        'isDirectory': isDirectory,
      }, const Duration(minutes: 2)),
    );
    if (review.workspaceId != workspaceId ||
        review.relativePath != relativePath ||
        review.isDirectory != isDirectory) {
      throw StateError('Host did not review the requested recovery item.');
    }
    return review;
  }

  Future<MobileWorkspaceTrashEntry> moveWorkspaceNativeToTrash(
    MobileWorkspaceNativeTrashReview review, {
    bool allowCrossVolume = false,
  }) async {
    if (!supportsWorkspaceNativeTrash) {
      throw UnsupportedError('Update the paired Host for native recovery.');
    }
    if (allowCrossVolume && !supportsWorkspaceCrossVolumeTrash) {
      throw UnsupportedError(
        'Update the paired Host for cross-volume recovery.',
      );
    }
    final response = await requestMap('mobile.workspaceRecovery.trash', {
      'workspaceId': review.workspaceId,
      'relativePath': review.relativePath,
      'isDirectory': review.isDirectory,
      'expectedToken': review.token,
      'confirmed': true,
      if (allowCrossVolume) 'allowCrossVolume': true,
    }, const Duration(minutes: 2));
    if (response['workspaceId'] != review.workspaceId ||
        response['relativePath'] != review.relativePath ||
        response['token'] != review.token ||
        response['trashed'] != true) {
      throw StateError(
        'Host did not confirm the requested recovery operation.',
      );
    }
    final item = MobileWorkspaceTrashEntry.fromJson(
      asJsonMap(response['item']),
    );
    if (!item.isNative ||
        item.relativePath != review.relativePath ||
        item.isDirectory != review.isDirectory ||
        item.entryCount != review.entryCount ||
        item.sizeBytes != review.sizeBytes ||
        item.sha256 != review.sha256 ||
        !_validNativeTrashEntry(item) ||
        (item.copyBased && !allowCrossVolume) ||
        item.sourceCleanupPending) {
      throw StateError('Host recovery receipt did not match the review.');
    }
    return item;
  }

  bool _validNativeTrashEntry(MobileWorkspaceTrashEntry item) =>
      item.isNative &&
      RegExp(r'^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$')
          .hasMatch(item.id) &&
      RegExp(r'^[0-9a-f]{64}$').hasMatch(item.sha256) &&
      item.relativePath.isNotEmpty &&
      item.sizeBytes >= 0 &&
      item.sizeBytes <= maxMobileWorkspaceDirectoryCopyBytes &&
      item.entryCount >= 0 &&
      item.entryCount <= maxMobileWorkspaceDirectoryRelocateEntries &&
      (item.isDirectory ||
          (item.entryCount == 1 &&
              item.sizeBytes <= maxMobileWorkspaceRegularRenameBytes)) &&
      (!item.sourceCleanupPending || item.copyBased) &&
      (item.sourceCleanupPending
          ? item.quarantineRelativePath == _recoveryQuarantinePath(item)
          : item.quarantineRelativePath == null);

  String _recoveryQuarantinePath(MobileWorkspaceTrashEntry item) {
    final separator = item.relativePath.lastIndexOf('/');
    final parent = separator < 0
        ? ''
        : item.relativePath.substring(0, separator + 1);
    return '$parent.alera-mobile-recovery-${item.id}.tmp';
  }

  Future<MobileWorkspaceTrashList> listWorkspaceNativeTrash(
    String workspaceId,
  ) async {
    if (!supportsWorkspaceNativeTrash) {
      throw UnsupportedError('Update the paired Host for native recovery.');
    }
    final result = MobileWorkspaceTrashList.fromJson(
      await requestMap('mobile.workspaceRecovery.list', {
        'workspaceId': workspaceId,
      }),
    );
    if (result.limit != 64 ||
        result.capacityBytes != 1024 * 1024 * 1024 ||
        result.items.length > result.limit ||
        result.items.any((item) => !_validNativeTrashEntry(item)) ||
        result.items.map((item) => item.id).toSet().length !=
            result.items.length) {
      throw const FormatException('Invalid native recovery list.');
    }
    return result;
  }

  Future<String> restoreWorkspaceNativeFromTrash({
    required String workspaceId,
    required MobileWorkspaceTrashEntry item,
    bool allowCrossVolume = false,
  }) async {
    if (!supportsWorkspaceNativeTrash || !_validNativeTrashEntry(item)) {
      throw StateError('Invalid or unsupported native recovery item.');
    }
    if ((allowCrossVolume && !supportsWorkspaceCrossVolumeTrash) ||
        (item.copyBased && !allowCrossVolume)) {
      throw UnsupportedError(
        'Cross-volume restoration requires a compatible Host and explicit confirmation.',
      );
    }
    final response = await requestMap('mobile.workspaceRecovery.restore', {
      'workspaceId': workspaceId,
      'trashId': item.id,
      'relativePath': item.relativePath,
      'sha256': item.sha256,
      'confirmed': true,
      if (allowCrossVolume) 'allowCrossVolume': true,
    }, const Duration(minutes: 2));
    if (response['workspaceId'] != workspaceId ||
        response['trashId'] != item.id ||
        response['relativePath'] != item.relativePath ||
        response['sha256'] != item.sha256 ||
        response['restored'] != true) {
      throw StateError(
        'Host did not confirm the requested recovery restoration.',
      );
    }
    return item.relativePath;
  }

  bool get supportsWorkspaceTextTrash =>
      runtimeCapabilities.contains(mobileWorkspaceTextTrashCapability);

  Future<MobileWorkspaceTrashEntry> moveWorkspaceTextToTrash({
    required String workspaceId,
    required String relativePath,
    required String expectedSha256,
  }) async {
    if (!supportsWorkspaceTextTrash) {
      throw UnsupportedError(
        'Update the paired runtime to move text to trash.',
      );
    }
    return MobileWorkspaceTrashEntry.fromJson(
      await requestMap('mobile.workspaceFile.trash', <String, Object?>{
        'workspaceId': workspaceId,
        'relativePath': relativePath,
        'expectedSha256': expectedSha256,
      }, const Duration(seconds: 30)),
    );
  }

  Future<MobileWorkspaceTrashList> listWorkspaceTextTrash(
    String workspaceId,
  ) async {
    if (!supportsWorkspaceTextTrash) {
      throw UnsupportedError('Update the paired runtime to view trash.');
    }
    return MobileWorkspaceTrashList.fromJson(
      await requestMap('mobile.workspaceTrash.list', <String, Object?>{
        'workspaceId': workspaceId,
      }),
    );
  }

  Future<String> restoreWorkspaceTextFromTrash({
    required String workspaceId,
    required String trashId,
  }) async {
    if (!supportsWorkspaceTextTrash) {
      throw UnsupportedError('Update the paired runtime to restore trash.');
    }
    final result = await requestMap(
      'mobile.workspaceTrash.restore',
      <String, Object?>{'workspaceId': workspaceId, 'trashId': trashId},
      const Duration(seconds: 30),
    );
    return result.requiredString('relativePath');
  }

  Future<String> renameWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String newName,
    required String expectedSha256,
  }) async {
    if (!supportsWorkspaceTextRename) {
      throw UnsupportedError('Update the paired runtime to rename text files.');
    }
    final response = await requestMap(
      'mobile.workspaceFile.rename',
      <String, Object?>{
        'workspaceId': workspaceId,
        'relativePath': relativePath,
        'newName': newName,
        'expectedSha256': expectedSha256,
      },
      const Duration(seconds: 30),
    );
    return response.requiredString('relativePath');
  }

  Future<MobileWorkspaceTextSaveResult> createWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String text,
  }) async {
    if (!supportsWorkspaceTextCreate) {
      throw UnsupportedError('Update the paired runtime to create text files.');
    }
    if (utf8.encode(text).length > 256 * 1024 || text.contains('\u0000')) {
      throw ArgumentError.value(
        text.length,
        'text',
        'Invalid text or exceeds 256 KiB',
      );
    }
    return MobileWorkspaceTextSaveResult.fromJson(
      await requestMap('mobile.workspaceFile.create', <String, Object?>{
        'workspaceId': workspaceId,
        'relativePath': relativePath,
        'text': text,
      }, const Duration(seconds: 30)),
    );
  }

  Future<MobileWorkspaceTextSaveResult> saveWorkspaceText({
    required String workspaceId,
    required String relativePath,
    required String expectedSha256,
    required String text,
  }) async {
    if (!supportsWorkspaceTextEdit) {
      throw UnsupportedError('Update the paired runtime to edit text files.');
    }
    if (utf8.encode(text).length > 256 * 1024) {
      throw ArgumentError.value(text.length, 'text', 'Edit exceeds 256 KiB');
    }
    return MobileWorkspaceTextSaveResult.fromJson(
      await requestMap('mobile.workspaceFile.write', <String, Object?>{
        'workspaceId': workspaceId,
        'relativePath': relativePath,
        'expectedSha256': expectedSha256,
        'text': text,
      }, const Duration(seconds: 30)),
    );
  }

  Future<MobileWorkspaceDirectoryPage> listWorkspaceDirectory({
    required String workspaceId,
    String relativePath = '',
    int offset = 0,
    int limit = 100,
    bool showHidden = false,
    MobileWorkspaceDirectoryView? view,
  }) async {
    if (!supportsWorkspaceDirectoryBrowse) {
      throw UnsupportedError('Update the paired runtime to browse folders.');
    }
    if (limit <= 0 || limit > maxMobileWorkspaceDirectoryPageEntries) {
      throw ArgumentError.value(limit, 'limit');
    }
    if (view != null && !supportsWorkspaceDirectoryView) {
      throw UnsupportedError(
        'Update the paired runtime for sorted folder views.',
      );
    }
    if (view != null && !view.valid) {
      throw ArgumentError('Invalid directory view.');
    }
    final response = await requestMap(
      'mobile.workspaceDirectory.list',
      <String, Object?>{
        'workspaceId': workspaceId,
        'relativePath': relativePath,
        'offset': offset,
        'limit': limit,
        'showHidden': showHidden,
        if (view != null) 'view': view.toJson(),
      },
    );
    if (view != null && !view.matchesEcho(response['view'])) {
      throw const FormatException('Host returned a different directory view.');
    }
    final page = MobileWorkspaceDirectoryPage.fromJson(response);
    if (view != null && page.items.any((entry) => !view.matchesEntry(entry))) {
      throw const FormatException(
        'Host returned an item outside the directory filter.',
      );
    }
    return page;
  }

  bool get supportsWorkspaceFileDiff =>
      runtimeCapabilities.contains(mobileWorkspaceFileDiffCapability);

  bool get supportsWorkspaceGitDiffArea =>
      supportsWorkspaceFileDiff &&
      runtimeCapabilities.contains(mobileWorkspaceGitDiffAreaCapability);

  bool get supportsWorkspaceGitStatus =>
      runtimeCapabilities.contains(mobileWorkspaceGitStatusCapability);

  bool get supportsWorkspaceGitBatch =>
      runtimeCapabilities.contains(mobileWorkspaceGitBatchCapability);

  Future<void> stageWorkspaceFiles({
    required String workspaceId,
    required List<String> relativePaths,
    required bool stage,
  }) async {
    if (!supportsWorkspaceGitBatch) {
      throw UnsupportedError('Update the Host for batch staging.');
    }
    if (relativePaths.isEmpty ||
        relativePaths.length > 200 ||
        relativePaths.toSet().length != relativePaths.length ||
        relativePaths.any((path) => path.isEmpty)) {
      throw ArgumentError('Select distinct changed files.');
    }
    final json = await requestMap('mobile.workspaceGit.stageBatch', {
      'workspaceId': workspaceId,
      'relativePaths': relativePaths,
      'stage': stage,
    }, const Duration(minutes: 2));
    final acknowledged = json['relativePaths'];
    if (json['workspaceId'] != workspaceId ||
        json['staged'] != stage ||
        acknowledged is! List ||
        acknowledged.length != relativePaths.length ||
        Iterable<int>.generate(relativePaths.length)
            .any((i) => acknowledged[i] != relativePaths[i])) {
      throw StateError('Host did not confirm the selected batch.');
    }
  }

  @override
  bool get supportsWorkspaceGitStash =>
      runtimeCapabilities.contains(mobileWorkspaceGitStashCapability);

  @override
  bool get supportsWorkspaceGitStashPreview =>
      runtimeCapabilities.contains(mobileWorkspaceGitStashPreviewCapability);

  @override
  bool get supportsWorkspaceGitStashManage =>
      supportsWorkspaceGitStash &&
      runtimeCapabilities.contains(mobileWorkspaceGitStashManageCapability);

  void _requireStashManagement(
    MobileGitStashState observed,
    String oid, {
    required bool pop,
  }) {
    if (!supportsWorkspaceGitStashManage) {
      throw UnsupportedError('Update the Host for stash Pop and Drop.');
    }
    if (!observed.canMutate ||
        (pop && observed.trackedChanges) ||
        !MobileGitCommitPreview.validOid(oid) ||
        observed.items.where((item) => item.oid == oid).length != 1) {
      throw ArgumentError(
        'Select one unique stash and a valid workspace state.',
      );
    }
  }

  MobileGitStashState _checkedStashManagementState(
    MobileGitStashState observed,
    Map<String, Object?> response,
  ) {
    final state = MobileGitStashState.fromJson(response);
    if (state.workspaceId != observed.workspaceId ||
        state.branch != observed.branch ||
        state.headOid != observed.headOid) {
      throw StateError('Host did not confirm the selected workspace.');
    }
    return state;
  }

  @override
  Future<MobileGitStashState> dropWorkspaceGitStash(
    MobileGitStashState observed,
    String oid,
  ) async {
    _requireStashManagement(observed, oid, pop: false);
    final response = await requestMap('mobile.workspaceGit.stashDrop', {
      ...observed.toExpectedJson(),
      'stashOid': oid,
      'confirmed': true,
    }, const Duration(minutes: 2));
    final state = _checkedStashManagementState(observed, response);
    if (response['removedOid'] != oid ||
        state.items.any((item) => item.oid == oid)) {
      throw StateError('Host did not confirm removal of the selected stash.');
    }
    return state;
  }

  @override
  Future<MobileGitStashPopResult> popWorkspaceGitStash(
    MobileGitStashState observed,
    String oid,
  ) async {
    _requireStashManagement(observed, oid, pop: true);
    final response = await requestMap('mobile.workspaceGit.stashPop', {
      ...observed.toExpectedJson(),
      'stashOid': oid,
      'confirmed': true,
    }, const Duration(minutes: 2));
    final state = _checkedStashManagementState(observed, response);
    final confirmed = response['dropConfirmed'];
    if (response['appliedOid'] != oid ||
        confirmed is! bool ||
        (confirmed &&
            (response['removedOid'] != oid ||
                state.items.any((item) => item.oid == oid))) ||
        (!confirmed && response['removedOid'] != null)) {
      throw StateError('Host did not confirm the selected stash pop result.');
    }
    return MobileGitStashPopResult(state: state, dropConfirmed: confirmed);
  }

  @override
  bool get supportsWorkspaceGitIgnore =>
      runtimeCapabilities.contains(mobileWorkspaceGitIgnoreCapability);

  @override
  Future<MobileGitIgnoreReview> reviewWorkspaceGitIgnore(
    String workspaceId,
    String relativePath,
  ) async {
    if (!supportsWorkspaceGitIgnore) {
      throw UnsupportedError('Update the Host for Git ignore rules.');
    }
    final review = MobileGitIgnoreReview.fromJson(
      await requestMap('mobile.workspaceGit.ignoreReview', {
        'workspaceId': workspaceId,
        'relativePath': relativePath,
      }),
    );
    if (review.workspaceId != workspaceId ||
        review.relativePath != relativePath) {
      throw StateError('Host did not review the selected file.');
    }
    return review;
  }

  @override
  Future<MobileGitIgnoreResult> ignoreWorkspaceGitFile(
    MobileGitIgnoreReview review,
  ) async {
    if (!supportsWorkspaceGitIgnore) {
      throw UnsupportedError('Update the Host for Git ignore rules.');
    }
    final result = await requestMap('mobile.workspaceGit.ignore', {
      'workspaceId': review.workspaceId,
      'relativePath': review.relativePath,
      'expectedToken': review.token,
      'confirmed': true,
    });
    if (result['workspaceId'] != review.workspaceId ||
        result['relativePath'] != review.relativePath ||
        result['pattern'] != review.pattern ||
        result['added'] is! bool ||
        result['ignored'] is! bool) {
      throw StateError('Host did not confirm the selected ignore rule.');
    }
    return MobileGitIgnoreResult(
      added: result['added'] as bool,
      ignored: result['ignored'] as bool,
    );
  }

  @override
  bool get supportsWorkspaceGitDiscard =>
      runtimeCapabilities.contains(mobileWorkspaceGitDiscardCapability);

  @override
  Future<MobileGitDiscardReview> reviewWorkspaceGitDiscard(
    String workspaceId,
    String relativePath,
  ) async {
    if (!supportsWorkspaceGitDiscard) {
      throw UnsupportedError('Update the Host for discard changes.');
    }
    final review = MobileGitDiscardReview.fromJson(
      await requestMap('mobile.workspaceGit.discardReview', {
        'workspaceId': workspaceId,
        'relativePath': relativePath,
      }),
    );
    if (review.workspaceId != workspaceId ||
        review.relativePath != relativePath) {
      throw StateError('Host did not review the selected file.');
    }
    return review;
  }

  @override
  Future<void> discardWorkspaceGitChanges(
    MobileGitDiscardReview observed,
  ) async {
    if (!supportsWorkspaceGitDiscard) {
      throw UnsupportedError('Update the Host for discard changes.');
    }
    final result = await requestMap('mobile.workspaceGit.discard', {
      'workspaceId': observed.workspaceId,
      'relativePath': observed.relativePath,
      'expectedToken': observed.token,
      'confirmed': true,
    });
    if (result['workspaceId'] != observed.workspaceId ||
        result['relativePath'] != observed.relativePath ||
        result['discarded'] != true) {
      throw StateError('Host did not confirm the selected discard.');
    }
  }

  @override
  Future<MobileGitStashPreview> previewWorkspaceGitStash(
    String workspaceId,
    String oid,
  ) async {
    if (!supportsWorkspaceGitStashPreview) {
      throw UnsupportedError('Update the Host for stash preview.');
    }
    if (!MobileGitCommitPreview.validOid(oid)) {
      throw ArgumentError('Select an exact stash identity.');
    }
    final preview = MobileGitStashPreview.fromJson(
      await requestMap('mobile.workspaceGit.stashPreview', {
        'workspaceId': workspaceId,
        'stashOid': oid,
      }),
    );
    if (preview.workspaceId != workspaceId || preview.oid != oid) {
      throw StateError('Host did not return the selected stash.');
    }
    return preview;
  }

  void _requireStashCapability() {
    if (!supportsWorkspaceGitStash) {
      throw UnsupportedError('Update the Host for Git stash.');
    }
  }

  @override
  Future<MobileGitStashState> loadWorkspaceGitStashes(
    String workspaceId,
  ) async {
    _requireStashCapability();
    final state = MobileGitStashState.fromJson(
      await requestMap('mobile.workspaceGit.stashList', {
        'workspaceId': workspaceId,
      }),
    );
    if (state.workspaceId != workspaceId) {
      throw StateError('Stash list belongs to a different workspace.');
    }
    return state;
  }

  @override
  Future<MobileGitStashState> saveWorkspaceGitStash(
    MobileGitStashState observed,
    String message,
  ) async {
    _requireStashCapability();
    if (!observed.canMutate ||
        !observed.trackedChanges ||
        utf8.encode(message).length > 512 ||
        message.contains(RegExp(r'[\r\n\x00]'))) {
      throw ArgumentError(
        'Select tracked changes and a single-line stash description.',
      );
    }
    final json = await requestMap('mobile.workspaceGit.stashSave', {
      ...observed.toExpectedJson(),
      'message': message,
    }, const Duration(minutes: 2));
    final state = MobileGitStashState.fromJson(json);
    final oid = json['savedOid'];
    if (state.workspaceId != observed.workspaceId ||
        state.branch != observed.branch ||
        state.headOid != observed.headOid ||
        oid is! String ||
        !MobileGitCommitPreview.validOid(oid) ||
        !state.items.any((item) => item.oid == oid)) {
      throw StateError('Host did not confirm the saved stash.');
    }
    return state;
  }

  @override
  Future<MobileGitStashState> applyWorkspaceGitStash(
    MobileGitStashState observed,
    String oid,
  ) async {
    _requireStashCapability();
    if (!observed.canMutate ||
        observed.trackedChanges ||
        !observed.items.any((item) => item.oid == oid)) {
      throw ArgumentError(
        'Select an existing stash and clean tracked working tree.',
      );
    }
    final json = await requestMap('mobile.workspaceGit.stashApply', {
      ...observed.toExpectedJson(),
      'stashOid': oid,
    }, const Duration(minutes: 2));
    final state = MobileGitStashState.fromJson(json);
    if (state.workspaceId != observed.workspaceId ||
        state.branch != observed.branch ||
        state.headOid != observed.headOid ||
        json['appliedOid'] != oid) {
      throw StateError('Host did not confirm the selected stash.');
    }
    return state;
  }

  @override
  bool get supportsWorkspaceGitSync =>
      runtimeCapabilities.contains(mobileWorkspaceGitSyncCapability);

  void _requireSyncCapability() {
    if (!supportsWorkspaceGitSync) {
      throw UnsupportedError('Update the Host for remote Git synchronization.');
    }
  }

  @override
  Future<MobileGitSyncState> loadWorkspaceGitSyncState(
    String workspaceId,
  ) async {
    _requireSyncCapability();
    final state = MobileGitSyncState.fromJson(
      await requestMap('mobile.workspaceGit.syncState', {
        'workspaceId': workspaceId,
      }),
    );
    if (state.workspaceId != workspaceId) {
      throw StateError('Git state belongs to a different workspace.');
    }
    return state;
  }

  @override
  Future<MobileGitSyncState> syncWorkspaceGit(
    MobileGitSyncState observed,
    MobileGitSyncAction action, {
    required String remote,
    String? remoteBranch,
  }) async {
    _requireSyncCapability();
    if (!observed.remotes.contains(remote)) {
      throw ArgumentError('Select a configured remote.');
    }
    if (action != .fetch && !observed.canSyncBranch) {
      throw StateError('Select an active local branch.');
    }
    final upstream = observed.upstream;
    switch (action) {
      case .fetch:
        break;
      case .pull:
        if (upstream?.remote != remote || !observed.clean) {
          throw StateError(
            'Pull requires a clean working tree and configured upstream.',
          );
        }
      case .push:
        if (remoteBranch == null ||
            remoteBranch.isEmpty ||
            (upstream == null
                ? remoteBranch != observed.branch
                : !upstream.matches(
                    MobileGitSyncTarget(remote: remote, branch: remoteBranch),
                  ))) {
          throw ArgumentError('Select the exact push destination.');
        }
      case .setUpstream:
        if (!observed.remoteBranches.any(
          (target) => target.remote == remote && target.branch == remoteBranch,
        )) {
          throw ArgumentError('Select a fetched remote-tracking branch.');
        }
    }
    final json = await requestMap('mobile.workspaceGit.sync', {
      ...observed.toExpectedJson(),
      'action': action.wireName,
      'remote': remote,
      'remoteBranch': ?remoteBranch,
    }, const Duration(minutes: 5));
    final state = MobileGitSyncState.fromJson(json);
    final expectedTarget =
        action == .setUpstream || (action == .push && upstream == null)
        ? MobileGitSyncTarget(remote: remote, branch: remoteBranch!)
        : upstream;
    if (json['action'] != action.wireName ||
        state.workspaceId != observed.workspaceId ||
        state.branch != observed.branch ||
        (action != .pull && state.headOid != observed.headOid) ||
        (expectedTarget == null
            ? state.upstream != null
            : !expectedTarget.matches(state.upstream))) {
      throw StateError(
        'Git synchronization result did not match the selected workspace and branch.',
      );
    }
    return state;
  }

  @override
  bool get supportsWorkspaceGitCommit =>
      runtimeCapabilities.contains(mobileWorkspaceGitCommitCapability);

  void _requireCommitCapability() {
    if (!supportsWorkspaceGitCommit) {
      throw UnsupportedError('Update the Host to commit from mobile.');
    }
  }

  @override
  Future<MobileGitCommitPreview> loadWorkspaceGitCommitPreview(
    String workspaceId,
  ) async {
    _requireCommitCapability();
    final preview = MobileGitCommitPreview.fromJson(
      await requestMap('mobile.workspaceGit.commitPreview', {
        'workspaceId': workspaceId,
      }),
    );
    if (preview.workspaceId != workspaceId) {
      throw StateError('Host returned the wrong workspace.');
    }
    return preview;
  }

  @override
  Future<MobileGitStagedPatch> loadWorkspaceGitStagedPatch(
    MobileGitCommitPreview preview,
    String path,
  ) async {
    _requireCommitCapability();
    if (!preview.paths.contains(path)) {
      throw ArgumentError('Select a reviewed staged file.');
    }
    final json = await requestMap('mobile.workspaceGit.commitPatch', {
      ...preview.toExpectedJson(),
      'relativePath': path,
    });
    if (!preview.matchesResponse(json) || json['relativePath'] != path) {
      throw StateError('Staged patch no longer matches the reviewed tree.');
    }
    return MobileGitStagedPatch.fromJson(json);
  }

  @override
  Future<String> generateWorkspaceGitCommitMessage(
    MobileGitCommitPreview preview,
  ) async {
    _requireCommitCapability();
    if (preview.stagedFiles == 0) {
      throw StateError('Stage at least one file.');
    }
    final json = await requestMap(
      'mobile.workspaceGit.commitMessage',
      preview.toExpectedJson(),
      const Duration(minutes: 15),
    );
    if (!preview.matchesResponse(json)) {
      throw StateError('Staged changes changed during AI generation.');
    }
    final message = json.requiredString('text').trim();
    if (message.isEmpty) {
      throw const FormatException('AI returned an empty commit message.');
    }
    return message;
  }

  @override
  Future<String> commitWorkspaceGitStaged(
    MobileGitCommitPreview preview,
    String message,
  ) async {
    _requireCommitCapability();
    if (preview.stagedFiles == 0 ||
        message.trim().isEmpty ||
        utf8.encode(message).length > 65536) {
      throw ArgumentError(
        'A reviewed staged tree and commit message are required.',
      );
    }
    final json = await requestMap('mobile.workspaceGit.commit', {
      ...preview.toExpectedJson(),
      'message': message.trim(),
    }, const Duration(minutes: 2));
    final oid = json.requiredString('commitOid');
    if (!preview.matchesResponse(json, headKey: 'parentOid') ||
        !MobileGitCommitPreview.validOid(oid)) {
      throw StateError('Host did not confirm the exact reviewed commit.');
    }
    return oid;
  }

  bool get supportsWorkspaceGitStage =>
      runtimeCapabilities.contains(mobileWorkspaceGitStageCapability);

  bool get supportsWorkspaceGitHistory =>
      runtimeCapabilities.contains(mobileWorkspaceGitHistoryCapability);

  bool get supportsWorkspaceGitCompare =>
      runtimeCapabilities.contains(mobileWorkspaceGitCompareCapability);

  bool get supportsWorkspaceGitFullContext =>
      runtimeCapabilities.contains(mobileWorkspaceGitFullContextCapability);

  bool get supportsWorkspaceGitBranchHistory =>
      runtimeCapabilities.contains(mobileWorkspaceGitBranchHistoryCapability);

  bool get supportsWorkspaceGitHistoryPaging =>
      runtimeCapabilities.contains(mobileWorkspaceGitHistoryPagingCapability);

  bool get supportsWorkspaceGitSavedBranchHistory =>
      supportsWorkspaceGitHistory &&
      supportsWorkspaceGitBranchHistory &&
      supportsWorkspaceGitHistoryPaging &&
      runtimeCapabilities.contains(mobileWorkspaceGitSavedBranchHistoryCapability);

  bool get supportsWorkspaceGitSavedBranchRefresh =>
      supportsWorkspaceGitSavedBranchHistory &&
      runtimeCapabilities.contains(mobileWorkspaceGitSavedBranchRefreshCapability);

  bool get supportsWorkspaceGitTagHistory =>
      supportsWorkspaceGitHistoryPaging &&
      supportsWorkspaceGitBranchHistory &&
      runtimeCapabilities.contains(mobileWorkspaceGitTagHistoryCapability);

  bool get supportsWorkspaceGitArchive =>
      runtimeCapabilities.contains(mobileWorkspaceGitArchiveCapability);

  @override
  bool get supportsWorkspaceGitFileHistory =>
      supportsWorkspaceGitBranchHistory &&
      supportsWorkspaceGitCompare &&
      runtimeCapabilities.contains(mobileWorkspaceGitFileHistoryCapability);

  @override
  bool get supportsWorkspaceGitFileCompare =>
      runtimeCapabilities.contains(mobileWorkspaceGitFileCompareCapability);

  @override
  bool get supportsWorkspaceGitFileLatest =>
      supportsWorkspaceGitFileCompare &&
      runtimeCapabilities.contains(mobileWorkspaceGitFileLatestCapability);

  @override
  Future<MobileGitFileLatestComparison> compareWorkspaceGitFileLatest(
    String workspaceId, {
    required String relativePath,
    bool fullContext = false,
    MobileGitFileLatestComparison? expected,
  }) async {
    if (!supportsWorkspaceGitFileLatest) {
      throw UnsupportedError(
        'Update the paired Host for latest file revision.',
      );
    }
    if (workspaceId.isEmpty ||
        !isMobileGitFileHistoryPath(relativePath) ||
        (expected != null &&
            (expected.workspaceId != workspaceId ||
                expected.relativePath != relativePath))) {
      throw ArgumentError('Invalid file revision scope.');
    }
    return MobileGitFileLatestComparison.fromJson(
      await requestMap('mobile.workspaceGit.fileCompare', {
        'mode': 'latest',
        'workspaceId': workspaceId,
        'relativePath': relativePath,
        'fullContext': fullContext,
        if (expected != null) 'expectedInstanceId': expected.instanceId,
        if (expected != null) 'expectedHeadOid': expected.headOid,
      }, const Duration(minutes: 2)),
      workspaceId: workspaceId,
      relativePath: relativePath,
      fullContext: fullContext,
      expected: expected,
    );
  }

  @override
  bool get supportsWorkspaceGitBlame =>
      supportsWorkspaceGitFileHistory &&
      runtimeCapabilities.contains(mobileWorkspaceGitBlameCapability);

  @override
  Future<MobileGitBlamePage> loadWorkspaceGitBlame(
    String workspaceId, {
    required String relativePath,
    required MobileGitBlameVersion version,
    MobileGitBlameCursor? cursor,
  }) async {
    if (!supportsWorkspaceGitBlame) {
      throw UnsupportedError('Update the paired Host for Git blame.');
    }
    if (workspaceId.isEmpty || !isMobileGitFileHistoryPath(relativePath)) {
      throw ArgumentError('Invalid workspace or file path.');
    }
    return MobileGitBlamePage.fromJson(
      await requestMap('mobile.workspaceGit.blame', {
        'mode': 'lines',
        'workspaceId': workspaceId,
        'relativePath': relativePath,
        'version': version.name,
        if (cursor != null) 'cursor': cursor.toJson(),
      }, const Duration(minutes: 2)),
      workspaceId: workspaceId,
      relativePath: relativePath,
      version: version,
      cursor: cursor,
    );
  }

  @override
  Future<MobileGitFileHistoryEntry> loadWorkspaceGitBlameCommit(
    MobileGitBlamePage page,
    MobileGitBlameLine line,
  ) async {
    if (!supportsWorkspaceGitBlame) {
      throw UnsupportedError('Update the paired Host for Git blame.');
    }
    if (!line.canOpenCommit ||
        !page.lines.contains(line) ||
        !isMobileGitFileHistoryPath(page.relativePath) ||
        !isMobileGitFileHistoryPath(line.originPath!)) {
      throw ArgumentError('Select a reviewed committed line.');
    }
    return decodeMobileGitBlameCommit(
      await requestMap('mobile.workspaceGit.blame', {
        'mode': 'commit',
        'workspaceId': page.workspaceId,
        'relativePath': page.relativePath,
        'expectedInstanceId': page.instanceId,
        'expectedHeadOid': page.headOid,
        'commitId': line.commitId,
        'originPath': line.originPath,
      }, const Duration(minutes: 2)),
      page,
      line,
    );
  }

  @override
  Future<MobileGitFileCompareCatalog> loadWorkspaceGitFileCompareBranches(
    String workspaceId, {
    required String relativePath,
  }) async {
    if (!supportsWorkspaceGitFileCompare) {
      throw UnsupportedError(
        'Update the paired Host for file branch comparisons.',
      );
    }
    if (workspaceId.isEmpty || !isMobileGitFileHistoryPath(relativePath)) {
      throw ArgumentError('Invalid workspace or file path.');
    }
    return MobileGitFileCompareCatalog.fromJson(
      await requestMap('mobile.workspaceGit.fileCompare', {
        'mode': 'branches',
        'workspaceId': workspaceId,
        'relativePath': relativePath,
      }, const Duration(minutes: 2)),
      workspaceId: workspaceId,
      relativePath: relativePath,
    );
  }

  @override
  Future<MobileGitFileComparison> compareWorkspaceGitFile(
    MobileGitFileCompareCatalog catalog,
    MobileGitFileCompareBranch branch, {
    bool fullContext = false,
  }) async {
    if (!supportsWorkspaceGitFileCompare) {
      throw UnsupportedError(
        'Update the paired Host for file branch comparisons.',
      );
    }
    if (!catalog.contains(branch) ||
        !isMobileGitFileHistoryPath(catalog.relativePath)) {
      throw ArgumentError('Select a reviewed branch and file.');
    }
    return MobileGitFileComparison.fromJson(
      await requestMap('mobile.workspaceGit.fileCompare', {
        'mode': 'compare',
        'workspaceId': catalog.workspaceId,
        'relativePath': catalog.relativePath,
        'expectedInstanceId': catalog.instanceId,
        'branch': branch.toJson(),
        'fullContext': fullContext,
      }, const Duration(minutes: 2)),
      catalog: catalog,
      branch: branch,
      fullContext: fullContext,
    );
  }

  @override
  Future<MobileGitFileHistoryPage> loadWorkspaceGitFileHistory(
    String workspaceId, {
    required String relativePath,
    MobileGitHistoryCursor? cursor,
    int limit = 60,
  }) async {
    if (!supportsWorkspaceGitFileHistory) {
      throw UnsupportedError('Update the paired Host for file history.');
    }
    if (limit < 1 || limit > 100 || !isMobileGitFileHistoryPath(relativePath)) {
      throw ArgumentError('Invalid file history path or limit.');
    }
    return MobileGitFileHistoryPage.fromJson(
      await requestMap('mobile.workspaceGit.fileHistory', {
        'workspaceId': workspaceId,
        'relativePath': relativePath,
        'limit': limit,
        if (cursor != null) 'cursor': cursor.toJson(),
      }, const Duration(minutes: 2)),
      workspaceId: workspaceId,
      relativePath: relativePath,
      limit: limit,
      cursor: cursor,
    );
  }

  @override
  Future<MobileWorkspaceGitRevisionPatch> loadWorkspaceGitFileHistoryPatch({
    required String workspaceId,
    required String relativePath,
    required String? baseCommit,
    required String targetCommit,
  }) async {
    if (!supportsWorkspaceGitFileHistory) {
      throw UnsupportedError('Update the paired Host for file history.');
    }
    if (!isMobileGitFileHistoryPath(relativePath) ||
        !MobileGitCommitPreview.validOid(targetCommit) ||
        (baseCommit != null && !MobileGitCommitPreview.validOid(baseCommit))) {
      throw ArgumentError('Invalid file history patch identity.');
    }
    final result = await loadWorkspaceGitBranchRevisionPatch(
      workspaceId: workspaceId,
      relativePath: relativePath,
      baseCommit: baseCommit,
      targetCommit: targetCommit,
    );
    if (result.relativePath != relativePath ||
        result.targetCommit != targetCommit ||
        result.baseCommit != baseCommit ||
        result.selectedTag != null ||
        !result.includeBranches ||
        result.fullContext) {
      throw StateError('Host did not confirm the requested file patch.');
    }
    return result;
  }

  Future<MobileWorkspaceGitHistory> loadWorkspaceGitTagHistoryPage(
    String workspaceId, {
    required MobileGitSelectedTag tag,
    MobileGitHistoryCursor? cursor,
    int limit = 60,
  }) async {
    if (!supportsWorkspaceGitTagHistory) {
      throw UnsupportedError('Update the paired Host for tag history.');
    }
    if (limit < 1 || limit > 100) throw ArgumentError.value(limit, 'limit');
    final result = MobileWorkspaceGitHistory.fromJson(
      await requestMap('mobile.workspaceGit.history', {
        'workspaceId': workspaceId,
        'limit': limit,
        'branchScope': 'all',
        'paged': true,
        'selectedTag': tag.toJson(),
        if (runtimeCapabilities.contains(mobileGitHistoryDeltaCapability))
          'historyDeltaV1': true,
        if (cursor != null) 'cursor': cursor.toJson(),
      }),
    );
    final offset = cursor?.offset ?? 0;
    final loaded = offset + result.commits.length;
    if (!result.paged ||
        result.branchScope != 'all' ||
        result.unchanged ||
        (result.snapshot != null && result.snapshot!.count != loaded) ||
        result.selectedBranch != null ||
        !tag.matches(result.selectedTag) ||
        result.commits.length > limit ||
        loaded > 1000 ||
        result.commits.map((commit) => commit.id).toSet().length !=
            result.commits.length ||
        (offset == 0 &&
            (result.commits.isEmpty ||
                result.commits.first.id != tag.commitOid)) ||
        (result.nextCursor != null &&
            (result.truncated != true ||
                result.nextCursor!.offset != loaded ||
                loaded <= offset)) ||
        (result.truncated == true &&
            result.nextCursor == null &&
            loaded < 1000)) {
      throw StateError('Host did not confirm the selected tag history page.');
    }
    return result;
  }

  Future<MobileWorkspaceGitComparison> compareWorkspaceGitTagCommits({
    required String workspaceId,
    required MobileGitSelectedTag tag,
    String? baseCommit,
    required String targetCommit,
  }) async {
    if (!supportsWorkspaceGitTagHistory || !supportsWorkspaceGitCompare) {
      throw UnsupportedError('Update the paired Host for tag comparisons.');
    }
    final result = MobileWorkspaceGitComparison.fromJson(
      await requestMap('mobile.workspaceGit.compare', {
        'workspaceId': workspaceId,
        'baseCommit': ?baseCommit,
        'targetCommit': targetCommit,
        'selectedTag': tag.toJson(),
      }),
    );
    if (result.includeBranches || !tag.matches(result.selectedTag)) {
      throw StateError('Host did not confirm tag comparison.');
    }
    return result;
  }

  Future<MobileWorkspaceGitRevisionPatch> loadWorkspaceGitTagRevisionPatch({
    required String workspaceId,
    required MobileGitSelectedTag tag,
    String? baseCommit,
    required String targetCommit,
    required String relativePath,
    bool fullContext = false,
  }) async {
    if (!supportsWorkspaceGitTagHistory ||
        !supportsWorkspaceGitCompare ||
        (fullContext && !supportsWorkspaceGitFullContext)) {
      throw UnsupportedError('Update the paired Host for tag patches.');
    }
    final result = MobileWorkspaceGitRevisionPatch.fromJson(
      await requestMap('mobile.workspaceGit.revisionPatch', {
        'workspaceId': workspaceId,
        'baseCommit': ?baseCommit,
        'targetCommit': targetCommit,
        'relativePath': relativePath,
        'selectedTag': tag.toJson(),
        if (fullContext) 'fullContext': true,
      }),
    );
    if (result.includeBranches ||
        !tag.matches(result.selectedTag) ||
        result.fullContext != fullContext) {
      throw StateError('Host did not confirm tag patch.');
    }
    return result;
  }

  Future<MobileGitArchiveReceipt> startWorkspaceGitArchive({
    required String workspaceId,
    required String targetOid,
    required MobileGitArchiveFormat format,
    MobileGitSelectedTag? tag,
  }) async {
    if (!supportsWorkspaceGitArchive) {
      throw UnsupportedError('Update the paired Host for Git archives.');
    }
    final result = MobileGitArchiveReceipt.fromJson(
      await requestMap('mobile.workspaceGit.archiveStart', {
        'workspaceId': workspaceId,
        'targetOid': targetOid,
        'format': format.name,
        if (tag != null) 'selectedTag': tag.toJson(),
      }, const Duration(minutes: 2)),
    );
    if (result.workspaceId != workspaceId ||
        result.targetOid != targetOid ||
        result.format != format) {
      // Do not expose an archive whose target was not the reviewed commit.
      try {
        await releaseWorkspaceGitArchive(result);
      } on Object {
        /* Host expiry releases it. */
      }
      throw StateError('Host returned a different Git archive.');
    }
    return result;
  }

  Future<Uint8List> readWorkspaceGitArchive(
    MobileGitArchiveReceipt receipt,
    int offset,
  ) async {
    const length = maxMobileGitArchiveChunkBytes;
    final response = await requestMap('mobile.workspaceGit.archiveRead', {
      'workspaceId': receipt.workspaceId,
      'archiveId': receipt.archiveId,
      'offset': offset,
      'length': length,
    }, const Duration(seconds: 30));
    return decodeMobileGitArchiveChunk(receipt, offset, length, response);
  }

  Future<void> releaseWorkspaceGitArchive(
    MobileGitArchiveReceipt receipt,
  ) async {
    await requestMap('mobile.workspaceGit.archiveRelease', {
      'workspaceId': receipt.workspaceId,
      'archiveId': receipt.archiveId,
    }, const Duration(seconds: 10));
  }

  Future<MobileWorkspaceGitHistory> loadWorkspaceGitHistoryPage(
    String workspaceId, {
    required MobileGitBranchScope scope,
    MobileGitSelectedBranch? selectedBranch,
    MobileGitHistoryCursor? cursor,
    int limit = 60,
  }) async {
    if (!supportsWorkspaceGitHistoryPaging ||
        !supportsWorkspaceGitBranchHistory ||
        !supportsWorkspaceGitHistory) {
      throw UnsupportedError('Update the paired Host for paged Git history.');
    }
    if (limit < 1 || limit > 100) throw ArgumentError.value(limit, 'limit');
    if (selectedBranch != null && scope != MobileGitBranchScope.all) {
      throw ArgumentError('A selected branch requires the all-branches scope.');
    }
    final result = MobileWorkspaceGitHistory.fromJson(
      await requestMap('mobile.workspaceGit.history', {
        'workspaceId': workspaceId,
        'limit': limit,
        'branchScope': scope.wireName,
        'paged': true,
        if (selectedBranch != null) 'selectedBranch': selectedBranch.toJson(),
        if (runtimeCapabilities.contains(mobileGitHistoryDeltaCapability))
          'historyDeltaV1': true,
        if (cursor != null) 'cursor': cursor.toJson(),
      }),
    );
    return _validateGitHistoryPage(result, scope, selectedBranch, cursor, limit);
  }

  /// Resolve a saved desktop branch and load its initial history in one RPC.
  /// The Host must confirm one exact local/remote branch from its inventory.
  Future<MobileWorkspaceGitHistory> loadWorkspaceGitSavedBranchHistory(
    String workspaceId,
    String savedRef, {
    int limit = 60,
  }) => _loadWorkspaceGitSavedBranchHistory(workspaceId, savedRef, limit);

  /// Re-resolve the saved name, then confirm/reconstruct the previously
  /// loaded prefix in one request. A changed selection gets a full new page.
  Future<MobileWorkspaceGitHistory> refreshWorkspaceGitSavedBranchHistory(
    String workspaceId,
    String savedRef, {
    required MobileWorkspaceGitHistory previous,
    int limit = 60,
  }) => _loadWorkspaceGitSavedBranchHistory(
    workspaceId, savedRef, limit, previous: previous,
  );

  Future<MobileWorkspaceGitHistory> _loadWorkspaceGitSavedBranchHistory(
    String workspaceId,
    String savedRef,
    int limit, {
    MobileWorkspaceGitHistory? previous,
  }) async {
    if (!supportsWorkspaceGitSavedBranchHistory) {
      throw UnsupportedError('Update the Host for saved branch history.');
    }
    if (limit < 1 || limit > 100) throw ArgumentError.value(limit, 'limit');
    if (savedRef.isEmpty ||
        savedRef == 'HEAD' ||
        savedRef.length > 1037 ||
        savedRef.codeUnits.any((unit) => unit < 32 || unit == 127)) {
      throw ArgumentError.value(savedRef, 'savedRef');
    }
    bool matchesSaved(MobileGitSelectedBranch? branch) =>
        branch != null &&
        branch.name.isNotEmpty &&
        (savedRef == branch.name ||
            savedRef ==
                '${branch.remote ? 'refs/remotes/' : 'refs/heads/'}${branch.name}');
    final known = previous?.snapshot;
    if (previous != null &&
        (!supportsWorkspaceGitSavedBranchRefresh ||
            known == null ||
            known.count != previous.commits.length ||
            !previous.paged ||
            previous.unchanged ||
            previous.branchScope != 'all' ||
            previous.selectedTag != null ||
            !matchesSaved(previous.selectedBranch))) {
      throw ArgumentError('Invalid saved Git branch refresh snapshot.');
    }
    final deltaEnabled = runtimeCapabilities.contains(mobileGitHistoryDeltaCapability);
    final response = await requestMap('mobile.workspaceGit.history', {
      'workspaceId': workspaceId,
      'limit': limit,
      'branchScope': 'all',
      'paged': true,
      'savedBranchRef': savedRef,
      if (deltaEnabled) 'historyDeltaV1': true,
      if (known != null) 'knownSnapshot': known.toJson(),
    });
    final MobileWorkspaceGitHistory result;
    if (response.containsKey('historyDelta')) {
      if (!deltaEnabled || previous == null) {
        throw StateError('Unnegotiated saved Git history delta.');
      }
      result = applyMobileGitHistoryDelta(previous, response, limit: limit);
    } else {
      final receipt = MobileWorkspaceGitHistory.fromJson(response);
      if (receipt.unchanged) {
        if (previous == null) {
          throw StateError('Unrequested saved Git history confirmation.');
        }
        result = confirmMobileGitHistorySnapshot(previous, receipt);
      } else {
        result = _validateGitHistoryPage(
          receipt, MobileGitBranchScope.all, receipt.selectedBranch, null, limit,
        );
      }
    }
    final branch = result.selectedBranch;
    if (branch == null ||
        !matchesSaved(branch) ||
        result.refs.length != 1 ||
        result.refs.single.name != branch.name ||
        result.refs.single.remote != branch.remote ||
        result.commits.isEmpty ||
        result.commits.first.id != result.refs.single.commitId) {
      throw StateError('Host did not confirm the saved Git branch.');
    }
    return result;
  }

  MobileWorkspaceGitHistory _validateGitHistoryPage(
    MobileWorkspaceGitHistory result,
    MobileGitBranchScope scope,
    MobileGitSelectedBranch? selectedBranch,
    MobileGitHistoryCursor? cursor,
    int limit,
  ) {
    final offset = cursor?.offset ?? 0;
    final loaded = offset + result.commits.length;
    if (!result.paged ||
        result.branchScope != scope.wireName ||
        result.unchanged ||
        (result.snapshot != null && result.snapshot!.count != loaded) ||
        result.selectedTag != null ||
        !sameMobileGitBranch(selectedBranch, result.selectedBranch) ||
        result.commits.length > limit ||
        loaded > 1000 ||
        result.commits.map((commit) => commit.id).toSet().length !=
            result.commits.length ||
        (result.nextCursor != null &&
            (result.truncated != true ||
                result.nextCursor!.offset != loaded ||
                loaded <= offset)) ||
        (result.truncated == true &&
            result.nextCursor == null &&
            loaded < 1000)) {
      throw StateError('Host did not confirm the requested Git history page.');
    }
    return result;
  }

  /// A snapshot is advertised by the Host on an ordinary paged read. Older
  /// Hosts never advertise it and therefore keep using their original RPC.
  Future<MobileWorkspaceGitHistory> refreshWorkspaceGitHistorySnapshot(
    String workspaceId, {
    required MobileWorkspaceGitHistory previous,
    int limit = 60,
  }) async {
    final known = previous.snapshot;
    final scope = MobileGitBranchScope.values.byName(previous.branchScope);
    final tag = previous.selectedTag;
    if (!supportsWorkspaceGitHistoryPaging ||
        (tag != null && !supportsWorkspaceGitTagHistory) ||
        known == null ||
        !previous.paged ||
        previous.unchanged ||
        known.count != previous.commits.length ||
        limit < 1 ||
        limit > 100) {
      throw ArgumentError('Invalid Git history refresh snapshot.');
    }
    final deltaEnabled = runtimeCapabilities.contains(
      mobileGitHistoryDeltaCapability,
    );
    final response = await requestMap('mobile.workspaceGit.history', {
      'workspaceId': workspaceId,
      'limit': limit,
      'branchScope': scope.wireName,
      'paged': true,
      if (deltaEnabled) 'historyDeltaV1': true,
      if (previous.selectedBranch != null)
        'selectedBranch': previous.selectedBranch!.toJson(),
      if (tag != null) 'selectedTag': tag.toJson(),
      'knownSnapshot': known.toJson(),
    });
    if (response.containsKey('historyDelta')) {
      if (!deltaEnabled) throw StateError('Unnegotiated Git history delta.');
      return applyMobileGitHistoryDelta(previous, response, limit: limit);
    }
    final result = MobileWorkspaceGitHistory.fromJson(response);
    if (!result.paged ||
        result.branchScope != scope.wireName ||
        !sameMobileGitBranch(previous.selectedBranch, result.selectedBranch) ||
        !sameMobileGitTag(tag, result.selectedTag)) {
      throw StateError('Host did not confirm the requested Git history scope.');
    }
    if (result.unchanged) {
      return confirmMobileGitHistorySnapshot(previous, result);
    }
    // Cache misses, large rewrites, legacy Hosts and ineligible repositories
    // return an ordinary authoritative first page.
    final loaded = result.commits.length;
    if (loaded > limit ||
        (result.snapshot != null && result.snapshot!.count != loaded) ||
        result.commits.map((commit) => commit.id).toSet().length != loaded ||
        (tag != null &&
            (loaded == 0 || result.commits.first.id != tag.commitOid)) ||
        (result.nextCursor != null &&
            (result.truncated != true ||
                result.nextCursor!.offset != loaded ||
                loaded == 0)) ||
        (result.truncated == true && result.nextCursor == null)) {
      throw StateError('Host returned an invalid refreshed Git history page.');
    }
    return result;
  }

  Future<MobileWorkspaceGitHistory> loadWorkspaceGitBranchHistory(
    String workspaceId, {
    required MobileGitBranchScope scope,
    int limit = 60,
  }) async {
    if (!supportsWorkspaceGitBranchHistory || !supportsWorkspaceGitHistory) {
      throw UnsupportedError('Update the paired Host for branch history.');
    }
    if (limit < 1 || limit > 100) throw ArgumentError.value(limit, 'limit');
    final result = MobileWorkspaceGitHistory.fromJson(
      await requestMap('mobile.workspaceGit.history', {
        'workspaceId': workspaceId,
        'limit': limit,
        'branchScope': scope.wireName,
      }),
    );
    if (result.branchScope != scope.wireName) {
      throw StateError('Host did not confirm the selected branch scope.');
    }
    return result;
  }

  Future<MobileWorkspaceGitComparison> compareWorkspaceGitBranchCommits({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
  }) async {
    if (!supportsWorkspaceGitBranchHistory || !supportsWorkspaceGitCompare) {
      throw UnsupportedError('Update the paired Host for branch comparisons.');
    }
    final result = MobileWorkspaceGitComparison.fromJson(
      await requestMap('mobile.workspaceGit.compare', {
        'workspaceId': workspaceId,
        'baseCommit': ?baseCommit,
        'targetCommit': targetCommit,
        'includeBranches': true,
      }),
    );
    if (!result.includeBranches) {
      throw StateError('Host did not confirm branch comparison.');
    }
    return result;
  }

  Future<MobileWorkspaceGitRevisionPatch> loadWorkspaceGitBranchRevisionPatch({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
    required String relativePath,
    bool fullContext = false,
  }) async {
    if (!supportsWorkspaceGitBranchHistory ||
        !supportsWorkspaceGitCompare ||
        (fullContext && !supportsWorkspaceGitFullContext)) {
      throw UnsupportedError('Update the paired Host for branch patches.');
    }
    final result = MobileWorkspaceGitRevisionPatch.fromJson(
      await requestMap('mobile.workspaceGit.revisionPatch', {
        'workspaceId': workspaceId,
        'baseCommit': ?baseCommit,
        'targetCommit': targetCommit,
        'relativePath': relativePath,
        'includeBranches': true,
        if (fullContext) 'fullContext': true,
      }),
    );
    if (!result.includeBranches || result.fullContext != fullContext) {
      throw StateError('Host did not confirm branch patch scope.');
    }
    return result;
  }

  Future<MobileWorkspaceGitComparison> compareWorkspaceGitCommits({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
  }) async {
    if (!supportsWorkspaceGitCompare) {
      throw UnsupportedError(
        'Update the paired runtime to compare Git commits.',
      );
    }
    return MobileWorkspaceGitComparison.fromJson(
      await requestMap('mobile.workspaceGit.compare', <String, Object?>{
        'workspaceId': workspaceId,
        'baseCommit': ?baseCommit,
        'targetCommit': targetCommit,
      }),
    );
  }

  Future<MobileWorkspaceGitRevisionPatch> loadWorkspaceGitRevisionPatch({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
    required String relativePath,
  }) async {
    if (!supportsWorkspaceGitCompare) {
      throw UnsupportedError(
        'Update the paired runtime to view historical patches.',
      );
    }
    return MobileWorkspaceGitRevisionPatch.fromJson(
      await requestMap('mobile.workspaceGit.revisionPatch', <String, Object?>{
        'workspaceId': workspaceId,
        'baseCommit': ?baseCommit,
        'targetCommit': targetCommit,
        'relativePath': relativePath,
      }),
    );
  }

  /// Older Hosts may ignore unknown request fields. Require both the
  /// advertised capability and the returned mode acknowledgement.
  Future<MobileWorkspaceGitRevisionPatch> loadWorkspaceGitRevisionFullContext({
    required String workspaceId,
    String? baseCommit,
    required String targetCommit,
    required String relativePath,
  }) async {
    if (!supportsWorkspaceGitCompare || !supportsWorkspaceGitFullContext) {
      throw UnsupportedError('Update the paired runtime for full-file diffs.');
    }
    final result = MobileWorkspaceGitRevisionPatch.fromJson(
      await requestMap('mobile.workspaceGit.revisionPatch', <String, Object?>{
        'workspaceId': workspaceId,
        'baseCommit': ?baseCommit,
        'targetCommit': targetCommit,
        'relativePath': relativePath,
        'fullContext': true,
      }),
    );
    if (!result.fullContext) {
      throw StateError('Host did not acknowledge full-file context.');
    }
    return result;
  }

  Future<MobileWorkspaceGitHistory> loadWorkspaceGitHistory(
    String workspaceId, {
    int limit = 60,
  }) async {
    if (!supportsWorkspaceGitHistory) {
      throw UnsupportedError('Update the paired runtime for commit history.');
    }
    if (limit < 1 || limit > 100) {
      throw ArgumentError.value(limit, 'limit');
    }
    return MobileWorkspaceGitHistory.fromJson(
      await requestMap('mobile.workspaceGit.history', <String, Object?>{
        'workspaceId': workspaceId,
        'limit': limit,
      }),
    );
  }

  Future<void> stageWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    required bool stage,
  }) async {
    if (!supportsWorkspaceGitStage) {
      throw UnsupportedError('Update the paired runtime for Git staging.');
    }
    await requestMap('mobile.workspaceGit.stage', <String, Object?>{
      'workspaceId': workspaceId,
      'relativePath': relativePath,
      'stage': stage,
    });
  }

  bool get supportsPromptFileUpload =>
      runtimeCapabilities.contains(mobilePromptFileUploadCapability);

  bool get supportsPromptAttachmentRead =>
      runtimeCapabilities.contains(mobilePromptAttachmentReadCapability);

  Future<MobileWorkspaceQuickOpenSession> startWorkspaceQuickOpen(
    String workspaceId, {
    String? cwd,
    String? previousSessionId,
  }) async {
    _requireWorkspaceFiles();
    final normalizedCwd = cwd?.trim();
    return MobileWorkspaceQuickOpenSession.fromJson(
      await requestMap('mobile.workspaceQuickOpen.start', <String, Object?>{
        'previousSessionId': ?previousSessionId,
        'workspaceId': workspaceId,
        if (normalizedCwd != null && normalizedCwd.isNotEmpty)
          'cwd': normalizedCwd,
      }, _workspaceQuickOpenIndexTimeout),
    );
  }

  Future<List<MobileWorkspaceQuickOpenMatch>> searchWorkspaceQuickOpen(
    MobileWorkspaceQuickOpenSession session,
    String query, {
    int limit = 20,
  }) async {
    _requireWorkspaceFiles();
    final payload = await requestMap(
      'mobile.workspaceQuickOpen.search',
      <String, Object?>{
        'sessionId': session.id,
        'indexedFileCount': session.indexedFileCount,
        'query': query,
        'limit': limit,
      },
    );
    return <MobileWorkspaceQuickOpenMatch>[
      if (payload['items'] is List)
        for (final item in payload['items']! as List)
          if (item is Map)
            MobileWorkspaceQuickOpenMatch.fromJson(
              Map<String, Object?>.from(item),
            ),
    ];
  }

  Future<void> stopWorkspaceQuickOpen(
    MobileWorkspaceQuickOpenSession session,
  ) async {
    _requireWorkspaceFiles();
    await request('mobile.workspaceQuickOpen.stop', <String, Object?>{
      'sessionId': session.id,
    });
  }

  Future<MobileWorkspaceMediaReceipt> previewWorkspaceMedia({
    required String workspaceId,
    required MobileWorkspaceDirectoryEntry entry,
    required int maxEdge,
  }) async {
    if (!supportsWorkspaceMediaPreview) {
      throw UnsupportedError('Host media inspection is unavailable.');
    }
    if (!canRequestWorkspaceMediaPreview(entry, maxEdge)) {
      throw ArgumentError('Invalid media preview request.');
    }
    final response = await requestMap('mobile.workspaceFile.mediaPreview', {
      'workspaceId': workspaceId,
      'relativePath': entry.relativePath,
      'sizeBytes': entry.sizeBytes,
      'modifiedAtMs': entry.modifiedAtMs,
      'maxEdge': maxEdge,
    });
    return MobileWorkspaceMediaReceipt.checked(
      response,
      workspaceId,
      entry,
      maxEdge,
    );
  }

  Future<MobileWorkspaceImageReceipt> previewWorkspaceImage({
    required String workspaceId,
    required MobileWorkspaceDirectoryEntry entry,
    required int maxEdge,
  }) async {
    if (!supportsWorkspaceImagePreview) {
      throw UnsupportedError(
        'Update the paired Host for large image previews.',
      );
    }
    if ((maxEdge != 192 && maxEdge != 768) ||
        entry.isDirectory ||
        entry.sizeBytes <= 0 ||
        entry.sizeBytes > maxHostImagePreviewSourceBytes ||
        entry.relativePath.isEmpty ||
        entry.relativePath.contains(r'\') ||
        entry.relativePath
            .split('/')
            .any((part) => part.isEmpty || part == '.' || part == '..')) {
      throw ArgumentError('Invalid image preview request.');
    }
    final response = await requestMap('mobile.workspaceFile.imagePreview', {
      'workspaceId': workspaceId,
      'relativePath': entry.relativePath,
      'sizeBytes': entry.sizeBytes,
      'modifiedAtMs': entry.modifiedAtMs,
      'maxEdge': maxEdge,
    });
    return MobileWorkspaceImageReceipt.checked(
      response,
      workspaceId,
      entry,
      maxEdge,
    );
  }

  Future<MobileWorkspaceFileRange> readWorkspaceFile({
    required String workspaceId,
    required String relativePath,
    String? cwd,
    int offset = 0,
    int length = maxMobileWorkspaceFileRangeBytes,
  }) async {
    _requireWorkspaceFiles();
    final normalizedCwd = cwd?.trim();
    final payload = await requestMap(
      'mobile.workspaceFile.read',
      <String, Object?>{
        'workspaceId': workspaceId,
        'relativePath': relativePath,
        if (normalizedCwd != null && normalizedCwd.isNotEmpty)
          'cwd': normalizedCwd,
        'offset': offset,
        'length': length,
      },
    );
    return MobileWorkspaceFileRange(
      relativePath: payload.requiredString('relativePath'),
      offset: payload['offset']! as int,
      nextOffset: payload['nextOffset']! as int,
      totalBytes: payload['totalBytes']! as int,
      mimeType: payload.requiredString('mimeType'),
      isText: payload['isText'] == true,
      bytes: base64Decode(payload.requiredText('dataBase64')),
    );
  }

  Future<MobileWorkspaceFileDiff> diffWorkspaceFile({
    required String workspaceId,
    required String relativePath,
  }) async {
    if (!supportsWorkspaceFileDiff) {
      throw UnsupportedError('Update the paired runtime to view Git diffs.');
    }
    if (runtimeCapabilities.contains(mobileGitDiffSnapshotCapability)) {
      return _readWorkspaceGitDiffSnapshot(
        workspaceId,
        relativePath,
        null,
        false,
      );
    }
    final payload = await requestMap(
      'mobile.workspaceFile.diff',
      <String, Object?>{
        'workspaceId': workspaceId,
        'relativePath': relativePath,
      },
    );
    return MobileWorkspaceFileDiff.fromJson(payload);
  }

  /// Exact HEAD/index/worktree area. Older hosts may silently ignore unknown
  /// request fields, so both capability and response identity are required.
  Future<MobileWorkspaceFileDiff> diffWorkspaceFileArea({
    required String workspaceId,
    required String relativePath,
    required MobileGitDiffArea area,
    bool fullContext = false,
  }) async {
    if (!supportsWorkspaceGitDiffArea ||
        (fullContext && !supportsWorkspaceGitFullContext)) {
      throw UnsupportedError('Update the Host for scoped Git diffs.');
    }
    if (runtimeCapabilities.contains(mobileGitDiffSnapshotCapability)) {
      return _readWorkspaceGitDiffSnapshot(
        workspaceId,
        relativePath,
        area.name,
        fullContext,
      );
    }
    final result = MobileWorkspaceFileDiff.fromJson(
      await requestMap('mobile.workspaceFile.diff', {
        'workspaceId': workspaceId,
        'relativePath': relativePath,
        'area': area.name,
        if (fullContext) 'fullContext': true,
      }),
    );
    if (result.area != area.name ||
        result.relativePath != relativePath ||
        result.fullContext != fullContext) {
      throw StateError('Host did not confirm the exact Git diff area.');
    }
    return result;
  }

  Future<MobileWorkspaceFileDiff> diffWorkspaceFileFullContext({
    required String workspaceId,
    required String relativePath,
  }) async {
    if (!supportsWorkspaceFileDiff || !supportsWorkspaceGitFullContext) {
      throw UnsupportedError('Update the paired runtime for full-file diffs.');
    }
    if (runtimeCapabilities.contains(mobileGitDiffSnapshotCapability)) {
      return _readWorkspaceGitDiffSnapshot(
        workspaceId,
        relativePath,
        null,
        true,
      );
    }
    final result = MobileWorkspaceFileDiff.fromJson(
      await requestMap('mobile.workspaceFile.diff', <String, Object?>{
        'workspaceId': workspaceId,
        'relativePath': relativePath,
        'fullContext': true,
      }),
    );
    if (!result.fullContext) {
      throw StateError('Host did not acknowledge full-file context.');
    }
    return result;
  }

  Future<MobileWorkspaceFileDiff> _readWorkspaceGitDiffSnapshot(
    String workspaceId,
    String relativePath,
    String? area,
    bool fullContext,
  ) => _gitDiffSnapshot.read(
    workspaceId: workspaceId,
    relativePath: relativePath,
    area: area,
    fullContext: fullContext,
    enableDelta: runtimeCapabilities.contains(mobileGitDiffDeltaCapability),
    request: (payload) => requestMap('mobile.workspaceFile.diff', payload),
  );

  @override
  bool get supportsWorkspaceGitStatusPreview =>
      runtimeCapabilities.contains(mobileWorkspaceGitStatusPreviewCapability);

  @override
  Future<MobileWorkspaceGitStatus> loadWorkspaceGitStatusPreview(
    String workspaceId,
  ) async {
    if (!supportsWorkspaceGitStatusPreview) {
      throw UnsupportedError(
        'Update the paired runtime for Git status preview.',
      );
    }
    final allowRecent = runtimeCapabilities.contains(
      mobileWorkspaceGitRecentPreviewCapability,
    );
    final payload = await requestMap('mobile.workspaceGit.status', {
      'workspaceId': workspaceId,
      'statusScope': allowRecent ? 'preview' : 'index',
    }, const Duration(seconds: 3));
    final recent = allowRecent && payload['statusScope'] == 'recent';
    if (payload['workspaceId'] != workspaceId ||
        (!recent && payload['statusScope'] != 'index') ||
        payload['items'] is! List ||
        (payload['items'] as List).length > 200 ||
        payload['truncated'] is! bool) {
      throw const FormatException('Invalid Git index preview receipt.');
    }
    final result = MobileWorkspaceGitStatus.fromJson(payload);
    if (result.items.length != (payload['items'] as List).length ||
        (!recent &&
            result.items.any(
              (row) => row.untracked || (!row.staged && row.status != 'conflict'),
            )) ||
        result.items.map((row) => row.relativePath).toSet().length !=
            result.items.length) {
      throw const FormatException('Invalid Git index preview rows.');
    }
    return recent
        ? MobileWorkspaceGitStatus(
            items: result.items,
            truncated: result.truncated,
            detachedHead: result.detachedHead,
            checkoutSupported: result.checkoutSupported,
            recentPreview: true,
          )
        : result;
  }

  /// The changes for a screen with room for a long list. Older Hosts ignore
  /// the limit and stop at what fits a phone, which `truncated` tells.
  Future<MobileWorkspaceGitStatus> loadLongWorkspaceGitStatus(
    String workspaceId,
  ) async {
    if (!supportsWorkspaceGitStatus) {
      throw UnsupportedError('Update the runtime to view Git status.');
    }
    return MobileWorkspaceGitStatus.fromJson(
      await requestMap('mobile.workspaceGit.status', <String, Object?>{
        'workspaceId': workspaceId,
        'maxItems': 5000,
      }),
    );
  }

  Future<MobileWorkspaceGitStatus> loadWorkspaceGitStatus(
    String workspaceId, {
    bool initial = false,
  }) async {
    if (!supportsWorkspaceGitStatus) {
      throw UnsupportedError('Update the runtime to view Git status.');
    }
    final batch = initial &&
        runtimeCapabilities.contains(mobileWorkspaceGitStatusBatchCapability);
    if (runtimeCapabilities.contains(mobileGitListDeltaCapability)) {
      return _gitListDelta.readStatus(
        workspaceId,
        (payload) => requestMap('mobile.workspaceGit.status', {
          ...payload,
          if (batch) 'initialStatusBatchV1': true,
        }),
      );
    }
    return MobileWorkspaceGitStatus.fromJson(
      await requestMap('mobile.workspaceGit.status', <String, Object?>{
        'workspaceId': workspaceId,
        if (batch) 'initialStatusBatchV1': true,
      }),
    );
  }

  Future<MobileWorkspaceFileRange> readPromptAttachment({
    required String path,
    int offset = 0,
    int length = maxMobileWorkspaceFileRangeBytes,
  }) async {
    if (!supportsPromptAttachmentRead) {
      throw UnsupportedError(
        'Update the paired Alera runtime to preview attachments.',
      );
    }
    final payload = await requestMap(
      'mobile.promptAttachment.read',
      <String, Object?>{'path': path, 'offset': offset, 'length': length},
    );
    return MobileWorkspaceFileRange(
      relativePath: payload.requiredString('relativePath'),
      offset: payload['offset']! as int,
      nextOffset: payload['nextOffset']! as int,
      totalBytes: payload['totalBytes']! as int,
      mimeType: payload.requiredString('mimeType'),
      isText: payload['isText'] == true,
      bytes: base64Decode(payload.requiredText('dataBase64')),
    );
  }

  Future<PromptFileUploadResult> uploadPromptFile({
    required String name,
    required int sizeBytes,
    required Stream<List<int>> Function() openRead,
  }) async {
    if (!supportsPromptFileUpload) {
      throw UnsupportedError(
        'Update the paired Alera runtime to attach files.',
      );
    }
    if (sizeBytes <= 0 || sizeBytes > maxPromptFileBytes) {
      throw StateError('The selected file must be smaller than 32 MiB.');
    }
    String? uploadId;
    try {
      final started = await requestMap(
        'mobile.promptFile.start',
        <String, Object?>{'name': name, 'sizeBytes': sizeBytes},
      );
      uploadId = started.requiredString('uploadId');
      var offset = 0;
      await for (final bytes in openRead()) {
        for (var start = 0; start < bytes.length;) {
          final end = start + maxPromptFileChunkBytes < bytes.length
              ? start + maxPromptFileChunkBytes
              : bytes.length;
          final chunk = bytes.sublist(start, end);
          final response = await requestMap(
            'mobile.promptFile.chunk',
            <String, Object?>{
              'uploadId': uploadId,
              'offset': offset,
              'dataBase64': base64Encode(chunk),
            },
          );
          offset = response['nextOffset']! as int;
          start = end;
        }
      }
      if (offset != sizeBytes) {
        throw StateError('The selected file could not be read completely.');
      }
      return PromptFileUploadResult.fromJson(
        await requestMap('mobile.promptFile.complete', <String, Object?>{
          'uploadId': uploadId,
        }),
      );
    } on Object {
      if (uploadId != null) {
        try {
          await request('mobile.promptFile.cancel', <String, Object?>{
            'uploadId': uploadId,
          });
        } on Object catch (error, stackTrace) {
          Logger('MobileRuntimeCodexWorkspaceRequests').warning(
            'could not cancel failed prompt file upload',
            error,
            stackTrace,
          );
        }
      }
      rethrow;
    }
  }

  void _requireWorkspaceFiles() {
    if (!supportsCodexWorkspaceFiles) {
      throw UnsupportedError(
        'Update the paired Alera runtime to browse workspace files.',
      );
    }
  }
}
