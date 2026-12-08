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
    }, const Duration(seconds: 30));
    return MobileNestedGitScope.parse(response, workspaceId, gitRoot);
  }

  Future<MobileWorkspaceFileDiff> loadNestedGitPatch(
    MobileNestedGitScope scope,
    String path,
    MobileGitDiffArea area,
  ) async {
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
    }, const Duration(seconds: 30));
    return parseNestedGitPatch(response, scope, path, area);
  }
}
