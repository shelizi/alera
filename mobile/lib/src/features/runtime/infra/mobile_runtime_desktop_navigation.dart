part of 'mobile_runtime_client.dart';

mixin MobileRuntimeDesktopNavigationRequests {
  Set<String> get runtimeCapabilities;
  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]);

  bool get supportsDesktopNavigation =>
      runtimeCapabilities.contains(mobileDesktopNavigationCapability);

  Future<List<String>> listDesktopNavigationWindows() async {
    if (!supportsDesktopNavigation) {
      throw UnsupportedError('Desktop navigation is unavailable.');
    }
    final response = await requestMap(
      'mobile.desktopNavigation.windows',
      const {},
      const Duration(seconds: 8),
    );
    return parseDesktopNavigationWindows(response['windows']);
  }

  Future<DesktopNavigationReceipt> requestDesktopNavigation({
    required String workspaceId,
    required MobileWorkspaceDirectoryEntry entry,
    required String windowId,
    required DesktopNavigationAction action,
    required bool includeHidden,
  }) async {
    if (!supportsDesktopNavigation ||
        !validDesktopNavigationId(workspaceId) ||
        !validDesktopNavigationId(windowId) ||
        !canNavigateDesktopFile(entry) ||
        (!includeHidden && entry.name.startsWith('.'))) {
      throw ArgumentError('Invalid desktop navigation selection');
    }
    final target = DesktopNavigationTarget(
      workspaceId: workspaceId,
      relativePath: entry.relativePath,
      windowId: windowId,
      action: action,
    );
    final raw = await requestMap('mobile.desktopNavigation.request', {
      'workspaceId': workspaceId,
      'relativePath': entry.relativePath,
      'action': action.wire,
      'windowId': windowId,
      'confirmed': true,
      'includeHidden': includeHidden,
    }, const Duration(seconds: 15));
    return DesktopNavigationReceipt.parse(raw, target, initial: true);
  }

  Future<DesktopNavigationReceipt> pollDesktopNavigation(
    DesktopNavigationReceipt receipt,
  ) async {
    if (!supportsDesktopNavigation ||
        !receipt.pending ||
        !validDesktopNavigationRequestId(receipt.requestId)) {
      throw ArgumentError('Invalid desktop navigation receipt');
    }
    final raw = await requestMap('mobile.desktopNavigation.status', {
      'requestId': receipt.requestId,
    }, const Duration(seconds: 5));
    return DesktopNavigationReceipt.parse(
      raw,
      receipt.target,
      expectedRequestId: receipt.requestId,
    );
  }
}
