part of 'mobile_runtime_client.dart';

mixin MobileRuntimeNestedGitRequests {
  Set<String> get runtimeCapabilities;
  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]);

  bool get supportsNestedGitScope =>
      runtimeCapabilities.contains(mobileGitScopeReadCapability);

  bool get supportsNestedGitHistory =>
      supportsNestedGitScope &&
      runtimeCapabilities.contains(mobileGitScopeHistoryCapability);

  bool get supportsNestedGitIntegration =>
      supportsNestedGitHistory &&
      runtimeCapabilities.contains(mobileGitScopeIntegrateCapability);

  bool get supportsNestedGitRewrite =>
      supportsNestedGitIntegration &&
      runtimeCapabilities.contains(mobileGitScopeRewriteCapability);

  bool get supportsNestedGitRemoteIntegration =>
      supportsNestedGitIntegration &&
      supportsNestedGitRemote &&
      runtimeCapabilities.contains(mobileGitScopeRemoteIntegrateCapability);

  bool get supportsNestedGitRecovery =>
      supportsNestedGitIntegration &&
      runtimeCapabilities.contains(mobileGitScopeRecoveryCapability);

  Future<MobileNestedRecoveryState> loadNestedGitRecovery(
    MobileNestedGitHistoryPage anchor,
  ) async {
    if (!supportsNestedGitRecovery || anchor.scope.readOnly) {
      throw UnsupportedError('Update Host to recover nested Git operations.');
    }
    return MobileNestedRecoveryState.parse(
      await requestMap(
        'mobile.workspaceGit.scopeRecoveryState',
        MobileNestedRecoveryState.request(anchor),
        const Duration(seconds: 30),
      ),
      anchor,
    );
  }

  Future<MobileNestedRecoveryReview> reviewNestedGitRecovery(
    MobileNestedRecoverySelection selection,
  ) async {
    if (!supportsNestedGitRecovery) {
      throw UnsupportedError('Update Host to review nested Git recovery.');
    }
    return MobileNestedRecoveryReview.parse(
      await requestMap(
        'mobile.workspaceGit.scopeRecoveryReview',
        selection.request,
        const Duration(seconds: 60),
      ),
      selection,
    );
  }

  Future<MobileNestedRecoveryReceipt> applyNestedGitRecovery(
    MobileNestedRecoveryReview review,
  ) async {
    if (!supportsNestedGitRecovery) {
      throw UnsupportedError('Update Host to apply nested Git recovery.');
    }
    return review.verifyReceipt(
      await requestMap(
        'mobile.workspaceGit.scopeRecoveryApply',
        review.applyRequest,
        const Duration(seconds: 210),
      ),
    );
  }

  Future<MobileNestedIntegrationCatalog> loadNestedGitIntegration(
    MobileNestedGitHistoryPage anchor,
  ) async {
    if (!supportsNestedGitIntegration || anchor.scope.readOnly) {
      throw UnsupportedError('Update Host to inspect nested integration.');
    }
    return MobileNestedIntegrationCatalog.parse(
      await requestMap(
        'mobile.workspaceGit.scopeIntegrateTargets',
        MobileNestedIntegrationCatalog.request(anchor),
        const Duration(seconds: 30),
      ),
      anchor,
    );
  }

  Future<MobileNestedIntegrationReview> reviewNestedGitIntegration(
    MobileNestedIntegrationSelection selection,
  ) async {
    if (!supportsNestedGitIntegration ||
        selection.catalog.anchor.scope.readOnly ||
        (selection.target.isRemote && !supportsNestedGitRemoteIntegration) ||
        (selection.action.isRewrite && !supportsNestedGitRewrite) ||
        (selection.manualContents.isNotEmpty && !supportsNestedGitRecovery)) {
      throw UnsupportedError('Update Host to review nested integration.');
    }
    return MobileNestedIntegrationReview.parse(
      await requestMap(
        'mobile.workspaceGit.scopeIntegrateReview',
        selection.request,
        const Duration(seconds: 90),
      ),
      selection,
    );
  }

  Future<String> applyNestedGitIntegration(
    MobileNestedIntegrationReview review,
  ) async {
    if (!supportsNestedGitIntegration ||
        review.selection.catalog.anchor.scope.readOnly ||
        (review.selection.target.isRemote &&
            !supportsNestedGitRemoteIntegration) ||
        (review.selection.action.isRewrite && !supportsNestedGitRewrite) ||
        (review.selection.manualContents.isNotEmpty &&
            !supportsNestedGitRecovery)) {
      throw UnsupportedError('Update Host to apply nested integration.');
    }
    return review.verifyReceipt(
      await requestMap(
        'mobile.workspaceGit.scopeIntegrateApply',
        review.applyRequest,
        const Duration(seconds: 210),
      ),
    );
  }

  bool get supportsNestedGitFileHistory =>
      supportsNestedGitHistory &&
      runtimeCapabilities.contains(mobileGitScopeFileHistoryCapability);

  bool get supportsNestedGitRemote =>
      supportsNestedGitHistory &&
      runtimeCapabilities.contains(mobileGitScopeRemoteCapability);

  bool get supportsNestedGitTags =>
      supportsNestedGitHistory &&
      runtimeCapabilities.contains(mobileGitScopeTagCapability);

  bool get supportsNestedGitRemoteTags =>
      supportsNestedGitTags &&
      supportsNestedGitRemote &&
      runtimeCapabilities.contains(mobileGitScopeRemoteTagCapability);

  Future<MobileNestedRemoteTagCatalog> loadNestedGitRemoteTags(
    MobileNestedGitHistoryPage anchor,
    String remote,
  ) async {
    if (!supportsNestedGitRemoteTags || anchor.scope.readOnly) {
      throw UnsupportedError('Update Host to inspect remote tags.');
    }
    return MobileNestedRemoteTagCatalog.parse(
      await requestMap(
        'mobile.workspaceGit.scopeRemoteTagList',
        MobileNestedRemoteTagCatalog.request(anchor, remote),
        const Duration(seconds: 110),
      ),
      anchor,
      remote,
    );
  }

  Future<MobileNestedRemoteTagReview> reviewNestedGitRemoteTag(
    MobileNestedRemoteTagSelection selection,
  ) async {
    if (!supportsNestedGitRemoteTags) {
      throw UnsupportedError('Update Host to review remote tags.');
    }
    return MobileNestedRemoteTagReview.parse(
      await requestMap(
        'mobile.workspaceGit.scopeRemoteTagReview',
        selection.request,
        const Duration(seconds: 300),
      ),
      selection,
    );
  }

  Future<void> applyNestedGitRemoteTag(
    MobileNestedRemoteTagReview review,
  ) async {
    if (!supportsNestedGitRemoteTags) {
      throw UnsupportedError('Update Host to manage remote tags.');
    }
    review.verifyReceipt(
      await requestMap(
        'mobile.workspaceGit.scopeRemoteTagApply',
        review.applyRequest,
        const Duration(seconds: 480),
      ),
    );
  }

  Future<MobileNestedGitTagCatalog> loadNestedGitTags(
    MobileNestedGitHistoryPage anchor,
  ) async {
    if (!supportsNestedGitTags || anchor.scope.readOnly) {
      throw UnsupportedError('Update Host to inspect nested tags.');
    }
    return MobileNestedGitTagCatalog.parse(
      await requestMap(
        'mobile.workspaceGit.scopeTagList',
        MobileNestedGitTagCatalog.request(anchor),
        const Duration(seconds: 30),
      ),
      anchor,
    );
  }

  Future<MobileNestedGitTagReview> reviewNestedGitTag(
    MobileNestedGitTagSelection selection,
  ) async {
    if (!supportsNestedGitTags) {
      throw UnsupportedError('Update Host to review nested tags.');
    }
    return MobileNestedGitTagReview.parse(
      await requestMap(
        'mobile.workspaceGit.scopeTagReview',
        selection.request,
        const Duration(seconds: 30),
      ),
      selection,
    );
  }

  Future<MobileNestedGitTag?> applyNestedGitTag(
    MobileNestedGitTagReview review,
  ) async {
    if (!supportsNestedGitTags) {
      throw UnsupportedError('Update Host to manage nested tags.');
    }
    return review.verifyReceipt(
      await requestMap(
        'mobile.workspaceGit.scopeTagApply',
        review.applyRequest,
        const Duration(seconds: 60),
      ),
    );
  }

  bool get supportsNestedGitSync =>
      supportsNestedGitRemote &&
      runtimeCapabilities.contains(mobileGitScopeSyncCapability);

  bool get supportsNestedGitRemoteBranchActions =>
      supportsNestedGitSync &&
      runtimeCapabilities.contains(mobileGitScopeRemoteBranchCapability);

  bool get supportsNestedGitStash =>
      supportsNestedGitScope &&
      runtimeCapabilities.contains(mobileGitScopeStashCapability);

  bool get supportsNestedGitStashBatchIgnore =>
      supportsNestedGitStash &&
      runtimeCapabilities.contains(mobileGitScopeStashBatchIgnoreCapability);

  Future<MobileNestedGitStashCatalog> loadNestedGitStashes(
    MobileNestedGitScope scope,
  ) async {
    if (!supportsNestedGitStash || scope.readOnly) {
      throw UnsupportedError('Update Host for nested stashes.');
    }
    return MobileNestedGitStashCatalog.parse(
      await requestMap(
        'mobile.workspaceGit.scopeStashList',
        MobileNestedGitStashCatalog.request(scope),
        const Duration(seconds: 30),
      ),
      scope,
    );
  }

  Future<MobileGitStashPreview> loadNestedGitStashPreview(
    MobileNestedGitStashCatalog catalog,
    MobileNestedGitStashItem item,
  ) async {
    if (!supportsNestedGitStash) {
      throw UnsupportedError('Update Host for nested stashes.');
    }
    return catalog.parsePreview(
      await requestMap(
        'mobile.workspaceGit.scopeStashPreview',
        catalog.previewRequest(item),
        const Duration(seconds: 30),
      ),
      item,
    );
  }

  Future<MobileNestedGitStashReview> reviewNestedGitStash(
    MobileNestedGitStashSelection selection,
  ) async {
    if (!supportsNestedGitStash ||
        (selection.action.extended && !supportsNestedGitStashBatchIgnore)) {
      throw UnsupportedError('Update Host for nested stashes.');
    }
    return MobileNestedGitStashReview.parse(
      await requestMap(
        'mobile.workspaceGit.scopeStashReview',
        selection.request,
        const Duration(seconds: 60),
      ),
      selection,
    );
  }

  Future<String?> applyNestedGitStash(MobileNestedGitStashReview review) async {
    if (!supportsNestedGitStash ||
        (review.selection.action.extended &&
            !supportsNestedGitStashBatchIgnore) ||
        review.selection.action == MobileNestedGitStashAction.ignore) {
      throw UnsupportedError('Update Host for nested stashes.');
    }
    return review.verifyReceipt(
      await requestMap(
        'mobile.workspaceGit.scopeStashApply',
        review.applyRequest,
        const Duration(seconds: 210),
      ),
    );
  }

  Future<MobileGitIgnoreResult> applyNestedGitIgnore(
    MobileNestedGitStashReview review,
  ) async {
    if (!supportsNestedGitStashBatchIgnore ||
        review.selection.action != MobileNestedGitStashAction.ignore) {
      throw UnsupportedError('Update Host for nested ignore rules.');
    }
    return review.verifyIgnoreReceipt(
      await requestMap(
        'mobile.workspaceGit.scopeStashApply',
        review.applyRequest,
        const Duration(seconds: 60),
      ),
    );
  }

  Future<MobileNestedGitSyncReview> reviewNestedGitSync(
    MobileNestedGitSyncSelection selection,
  ) async {
    if (!supportsNestedGitSync ||
        (selection.action.remoteBranchAction &&
            !supportsNestedGitRemoteBranchActions)) {
      throw UnsupportedError('Update Host to synchronize nested repositories.');
    }
    final raw = await requestMap(
      'mobile.workspaceGit.scopeSyncReview',
      selection.request,
      const Duration(seconds: 30),
    );
    return MobileNestedGitSyncReview.parse(raw, selection);
  }

  Future<String> applyNestedGitSync(MobileNestedGitSyncReview review) async {
    if (!supportsNestedGitSync ||
        (review.selection.action.remoteBranchAction &&
            !supportsNestedGitRemoteBranchActions)) {
      throw UnsupportedError('Update Host to synchronize nested repositories.');
    }
    final raw = await requestMap(
      'mobile.workspaceGit.scopeSyncApply',
      review.applyRequest,
      Duration(seconds: review.selection.action.remoteBranchAction ? 480 : 210),
    );
    return review.verifyReceipt(raw);
  }

  Future<MobileNestedGitRemoteCatalog> loadNestedGitRemoteStatus(
    MobileNestedGitHistoryPage anchor,
  ) async {
    if (!supportsNestedGitRemote || anchor.scope.readOnly) {
      throw UnsupportedError('Update Host to inspect nested remotes.');
    }
    final raw = await requestMap(
      'mobile.workspaceGit.scopeRemoteStatus',
      MobileNestedGitRemoteCatalog.request(anchor),
      const Duration(seconds: 30),
    );
    return MobileNestedGitRemoteCatalog.parse(raw, anchor);
  }

  Future<MobileNestedGitFileHistoryPage> loadNestedGitFileHistory(
    MobileNestedGitHistoryPage anchor,
    String path, {
    int offset = 0,
  }) async {
    if (!supportsNestedGitFileHistory ||
        (anchor.scope.readOnly && !supportsNestedGitLinkedRead)) {
      throw UnsupportedError('Update Host to inspect nested file history.');
    }
    final raw = await requestMap(
      'mobile.workspaceGit.scopeFileHistory',
      nestedFileInspectionRequest(anchor, path, offset, blame: false),
      const Duration(seconds: 30),
    );
    return MobileNestedGitFileHistoryPage.parse(raw, anchor, path, offset);
  }

  Future<MobileNestedGitBlamePage> loadNestedGitBlame(
    MobileNestedGitHistoryPage anchor,
    String path, {
    int offset = 0,
  }) async {
    if (!supportsNestedGitFileHistory ||
        (anchor.scope.readOnly && !supportsNestedGitLinkedRead)) {
      throw UnsupportedError('Update Host to inspect nested blame.');
    }
    final raw = await requestMap(
      'mobile.workspaceGit.scopeBlame',
      nestedFileInspectionRequest(anchor, path, offset, blame: true),
      const Duration(seconds: 30),
    );
    return MobileNestedGitBlamePage.parse(raw, anchor, path, offset);
  }

  Future<MobileNestedGitHistoryPage> loadNestedGitHistory(
    MobileNestedGitScope scope, {
    int offset = 0,
    String? scopeToken,
  }) async {
    if (!supportsNestedGitHistory ||
        (scope.readOnly && !supportsNestedGitLinkedRead)) {
      throw UnsupportedError('Update Host to inspect nested history.');
    }
    final raw = await requestMap(
      'mobile.workspaceGit.scopeHistory',
      MobileNestedGitHistoryPage.request(scope, offset, scopeToken),
      const Duration(seconds: 30),
    );
    return MobileNestedGitHistoryPage.parse(raw, scope, offset, scopeToken);
  }

  Future<MobileNestedGitRevisionFiles> loadNestedGitRevision(
    MobileNestedGitRevisionSelection selection,
  ) async {
    if (!supportsNestedGitHistory ||
        (selection.page.scope.readOnly &&
            (!supportsNestedGitLinkedRead || selection.kind != 'commit')) ||
        (selection.kind == 'remote' && !supportsNestedGitRemote) ||
        (selection.kind == 'tag' && !supportsNestedGitTags)) {
      throw UnsupportedError('Update Host to inspect nested revisions.');
    }
    final raw = await requestMap(
      'mobile.workspaceGit.scopeRevisionFiles',
      selection.request,
      const Duration(seconds: 30),
    );
    return MobileNestedGitRevisionFiles.parse(raw, selection);
  }

  Future<MobileNestedGitRevisionPatch> loadNestedGitRevisionPatch(
    MobileNestedGitRevisionFiles files,
    String path,
  ) async {
    if (!supportsNestedGitHistory ||
        (files.selection.page.scope.readOnly &&
            (!supportsNestedGitLinkedRead ||
                files.selection.kind != 'commit')) ||
        (files.selection.kind == 'remote' && !supportsNestedGitRemote) ||
        (files.selection.kind == 'tag' && !supportsNestedGitTags)) {
      throw UnsupportedError('Update Host to inspect nested patches.');
    }
    final raw = await requestMap(
      'mobile.workspaceGit.scopeRevisionPatch',
      files.patchRequest(path),
      const Duration(seconds: 30),
    );
    return files.parsePatch(raw, path);
  }

  bool get supportsNestedGitLinkedRead =>
      supportsNestedGitScope &&
      runtimeCapabilities.contains(mobileGitScopeLinkedReadCapability);

  bool get supportsNestedGitLinkedIndex =>
      supportsNestedGitLinkedRead &&
      supportsNestedGitWrites &&
      runtimeCapabilities.contains(mobileGitScopeLinkedIndexCapability);
  bool get supportsNestedGitLinkedCommit =>
      supportsNestedGitLinkedRead &&
      supportsNestedGitWrites &&
      runtimeCapabilities.contains(mobileGitScopeLinkedCommitCapability);

  bool get supportsNestedGitGitlink =>
      supportsNestedGitLinkedRead &&
      runtimeCapabilities.contains(mobileGitScopeGitlinkCapability);

  bool get supportsNestedGitGitlinkUnstage =>
      supportsNestedGitGitlink &&
      runtimeCapabilities.contains(mobileGitScopeGitlinkUnstageCapability);

  bool get supportsNestedGitSubmoduleCheckout =>
      supportsNestedGitLinkedIndex &&
      supportsNestedGitGitlink &&
      runtimeCapabilities.contains(mobileGitScopeSubmoduleCheckoutCapability);

  Future<MobileNestedGitlinkReview> reviewNestedGitlinkUnstage(
    MobileNestedGitScope scope,
  ) async {
    if (!supportsNestedGitGitlinkUnstage) {
      throw UnsupportedError('Update Host to unstage parent gitlinks.');
    }
    return MobileNestedGitlinkReview.parse(
      await requestMap(
        'mobile.workspaceGit.scopeGitlinkReview',
        MobileNestedGitlinkReview.request(scope, unstage: true),
        const Duration(seconds: 60),
      ),
      scope,
      unstage: true,
    );
  }

  Future<MobileNestedSubmoduleCheckoutReview> reviewNestedSubmoduleCheckout(
    MobileNestedGitScope scope,
  ) async {
    if (!supportsNestedGitSubmoduleCheckout) {
      throw UnsupportedError(
        'Update Host to checkout recorded submodule commits.',
      );
    }
    return MobileNestedSubmoduleCheckoutReview.parse(
      await requestMap(
        'mobile.workspaceGit.scopeGitlinkReview',
        MobileNestedSubmoduleCheckoutReview.request(scope),
        const Duration(seconds: 90),
      ),
      scope,
    );
  }

  Future<String> applyNestedSubmoduleCheckout(
    MobileNestedSubmoduleCheckoutReview review,
  ) async {
    if (!supportsNestedGitSubmoduleCheckout) {
      throw UnsupportedError(
        'Update Host to checkout recorded submodule commits.',
      );
    }
    return review.verifyReceipt(
      await requestMap(
        'mobile.workspaceGit.scopeGitlinkApply',
        review.applyRequest,
        const Duration(seconds: 120),
      ),
    );
  }

  Future<MobileNestedGitlinkReview> reviewNestedGitlink(
    MobileNestedGitScope scope,
  ) async {
    if (!supportsNestedGitGitlink) {
      throw UnsupportedError('Update Host to stage a parent gitlink.');
    }
    return MobileNestedGitlinkReview.parse(
      await requestMap(
        'mobile.workspaceGit.scopeGitlinkReview',
        MobileNestedGitlinkReview.request(scope),
        const Duration(seconds: 60),
      ),
      scope,
    );
  }

  Future<String> applyNestedGitlink(MobileNestedGitlinkReview review) async {
    if (!supportsNestedGitGitlink ||
        (review.unstage && !supportsNestedGitGitlinkUnstage)) {
      throw UnsupportedError('Update Host to update a parent gitlink.');
    }
    return review.verifyReceipt(
      await requestMap(
        'mobile.workspaceGit.scopeGitlinkApply',
        review.applyRequest,
        const Duration(seconds: 60),
      ),
    );
  }

  Future<MobileNestedGitScope> loadNestedGitScope(
    String workspaceId,
    String gitRoot,
  ) async {
    if (!supportsNestedGitScope || !validNestedGitPath(gitRoot)) {
      throw ArgumentError('Unsupported nested Git root.');
    }
    final response = await requestMap('mobile.workspaceGit.scopeStatus', {
      'workspaceId': workspaceId,
      'gitRoot': gitRoot,
      if (supportsNestedGitLinkedRead) 'inspectLinked': true,
    }, const Duration(seconds: 30));
    final scope = MobileNestedGitScope.parse(response, workspaceId, gitRoot);
    if (scope.readOnly && !supportsNestedGitLinkedRead) {
      throw UnsupportedError('Update Host to inspect linked Git roots.');
    }
    return scope;
  }

  Future<MobileWorkspaceFileDiff> loadNestedGitPatch(
    MobileNestedGitScope scope,
    String path,
    MobileGitDiffArea area,
  ) async {
    if (scope.readOnly && !supportsNestedGitLinkedRead) {
      throw UnsupportedError('Update Host to inspect linked Git roots.');
    }
    if (!supportsNestedGitScope ||
        !validNestedGitPath(scope.gitRoot) ||
        !validNestedGitPath(path) ||
        !scope.changes(area).any((item) => item.relativePath == path)) {
      throw ArgumentError('Invalid nested Git change.');
    }
    final response = await requestMap('mobile.workspaceGit.scopePatch', {
      'workspaceId': scope.workspaceId,
      'gitRoot': scope.gitRoot,
      'relativePath': path,
      'area': area.name,
      if (scope.readOnly) 'inspectionToken': scope.inspectionToken,
    }, const Duration(seconds: 30));
    return parseNestedGitPatch(response, scope, path, area);
  }

  bool get supportsNestedGitWrites =>
      supportsNestedGitScope &&
      runtimeCapabilities.contains(mobileGitScopeWriteCapability);

  bool get supportsNestedGitBranchWrites =>
      supportsNestedGitWrites &&
      runtimeCapabilities.contains(mobileGitScopeBranchCapability);

  Future<MobileNestedGitBranchReview> reviewNestedGitBranch(
    MobileNestedGitScope scope,
    MobileNestedGitBranch source,
    MobileNestedGitBranchAction action,
    String? destination,
  ) async {
    if (!supportsNestedGitBranchWrites ||
        !validNestedBranchAction(scope, source, action, destination)) {
      throw UnsupportedError('Update Host to manage nested branches.');
    }
    final raw = await requestMap(
      'mobile.workspaceGit.scopeBranchReview',
      MobileNestedGitBranchReview.buildRequest(
        scope,
        source,
        action,
        destination,
      ),
      const Duration(seconds: 60),
    );
    return MobileNestedGitBranchReview.parse(
      raw,
      scope,
      source,
      action,
      destination,
    );
  }

  Future<void> applyNestedGitBranch(MobileNestedGitBranchReview review) async {
    if (!supportsNestedGitBranchWrites ||
        !validNestedBranchAction(
          review.scope,
          review.source,
          review.action,
          review.destination,
        )) {
      throw UnsupportedError('Update Host to manage nested branches.');
    }
    final raw = await requestMap('mobile.workspaceGit.scopeBranchApply', {
      ...review.request,
      'expectedToken': review.reviewToken,
      'confirmed': true,
    }, const Duration(seconds: 60));
    review.verifyApplied(raw);
  }

  Future<MobileNestedGitStageReview> reviewNestedGitStage(
    MobileNestedGitScope scope,
    List<String> paths,
    bool stage,
  ) async {
    if (!supportsNestedGitWrites ||
        (scope.readOnly && !supportsNestedGitLinkedIndex) ||
        !validNestedGitStageSelection(scope, paths, stage)) {
      throw ArgumentError('Invalid nested Git stage selection.');
    }
    final selected = List<String>.unmodifiable(paths);
    final raw = await requestMap('mobile.workspaceGit.scopeStageReview', {
      ...scope.writeAnchor,
      'relativePaths': selected,
      'stage': stage,
    }, const Duration(seconds: 60));
    return MobileNestedGitStageReview.parse(raw, scope, selected, stage);
  }

  Future<void> applyNestedGitStage(MobileNestedGitStageReview review) async {
    if (!supportsNestedGitWrites ||
        (review.scope.readOnly && !supportsNestedGitLinkedIndex)) {
      throw UnsupportedError('Update Host to write nested Git changes.');
    }
    final raw = await requestMap('mobile.workspaceGit.scopeStageApply', {
      ...review.scope.writeAnchor,
      'relativePaths': review.paths,
      'stage': review.stage,
      'expectedToken': review.reviewToken,
      'confirmed': true,
    }, const Duration(seconds: 60));
    review.verifyApplied(raw);
  }

  Future<MobileNestedGitCommitPreview> loadNestedGitCommitPreview(
    MobileNestedGitScope scope,
  ) async {
    if (!supportsNestedGitWrites ||
        (scope.readOnly && !supportsNestedGitLinkedCommit) ||
        !scope.canCommit ||
        scope.branch == null ||
        scope.detachedHead) {
      throw ArgumentError('Select a local branch in the nested repository.');
    }
    final raw = await requestMap('mobile.workspaceGit.scopeCommitPreview', {
      ...scope.writeAnchor,
    }, const Duration(seconds: 30));
    return MobileNestedGitCommitPreview.parse(raw, scope);
  }

  Future<MobileWorkspaceFileDiff> loadNestedGitCommitPatch(
    MobileNestedGitCommitPreview preview,
    String path,
  ) async {
    if (!supportsNestedGitWrites ||
        (preview.scope.readOnly && !supportsNestedGitLinkedCommit) ||
        !preview.paths.contains(path)) {
      throw ArgumentError('Select a reviewed nested Git path.');
    }
    final raw = await requestMap('mobile.workspaceGit.scopeCommitPatch', {
      ...preview.scope.writeAnchor,
      'relativePath': path,
      'expectedToken': preview.reviewToken,
    }, const Duration(seconds: 30));
    return preview.parsePatch(raw, path);
  }

  Future<String> commitNestedGit(
    MobileNestedGitCommitPreview preview,
    String message,
  ) async {
    final trimmed = message.trim();
    if (!supportsNestedGitWrites ||
        (preview.scope.readOnly && !supportsNestedGitLinkedCommit) ||
        preview.paths.isEmpty ||
        trimmed.isEmpty ||
        utf8.encode(trimmed).length > 64 * 1024 ||
        trimmed.contains('\u0000')) {
      throw ArgumentError('Invalid nested commit message or review.');
    }
    final raw = await requestMap('mobile.workspaceGit.scopeCommitApply', {
      ...preview.scope.writeAnchor,
      'expectedToken': preview.reviewToken,
      'message': trimmed,
      'confirmed': true,
    }, const Duration(seconds: 60));
    return preview.verifyCommit(raw);
  }
}
