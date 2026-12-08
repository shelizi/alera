part of 'mobile_runtime_client.dart';

mixin MobileRuntimeWorkspaceEntryDetailsRequests {
  Set<String> get runtimeCapabilities;
  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]);

  bool get supportsWorkspaceEntryDetails =>
      runtimeCapabilities.contains(mobileWorkspaceEntryDetailsCapability);

  Future<WorkspaceEntryDetails> inspectWorkspaceEntryDetails({
    required String workspaceId,
    required MobileWorkspaceDirectoryEntry entry,
    required bool includeHidden,
    bool calculateContents = false,
  }) async {
    if (!supportsWorkspaceEntryDetails ||
        !canInspectWorkspaceEntryDetails(entry) ||
        (!includeHidden && entry.name.startsWith('.')) ||
        (calculateContents && !entry.isDirectory)) {
      throw ArgumentError('Unsupported or invalid entry details request.');
    }
    final response = await requestMap('mobile.workspaceEntry.details', {
      'workspaceId': workspaceId,
      'relativePath': entry.relativePath,
      'isDirectory': entry.isDirectory,
      'includeHidden': includeHidden,
      'calculateContents': calculateContents,
    }, const Duration(seconds: 20));
    if (response['workspaceId'] != workspaceId) {
      throw const FormatException('Entry details workspace differs');
    }
    return WorkspaceEntryDetails.parse(
      response['details'],
      entry,
      includeHidden: includeHidden,
      calculateContents: calculateContents,
    );
  }
}
