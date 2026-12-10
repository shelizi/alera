part of 'mobile_runtime_client.dart';

mixin MobileRuntimeWorkspaceZipRequests {
  Set<String> get runtimeCapabilities;
  Future<Map<String, Object?>> requestMap(
    String type, [
    Map<String, Object?> payload = const {},
    Duration? timeout,
  ]);

  bool get supportsWorkspaceZip =>
      runtimeCapabilities.contains(mobileWorkspaceZipCapability);

  bool get supportsWorkspaceZipCreate =>
      runtimeCapabilities.contains(mobileWorkspaceZipCreateCapability);

  Future<WorkspaceZipCreateReview> reviewWorkspaceZipCreate({
    required String workspaceId,
    required WorkspaceZipCreateSelection selection,
    required String directory,
    required String name,
  }) async {
    if (!supportsWorkspaceZipCreate ||
        selection.destination(directory, name) == null) {
      throw ArgumentError('Invalid or unsupported ZIP creation.');
    }
    final response = await requestMap('mobile.workspaceZip.createReview', {
      'workspaceId': workspaceId,
      'sourceDirectory': selection.directory,
      'roots': selection.requestRoots,
      'showHidden': selection.showHidden,
      'destinationDirectory': directory,
      'newName': name,
    }, const Duration(minutes: 2));
    return WorkspaceZipCreateReview.parse(
      response,
      workspaceId,
      selection,
      directory,
      name,
    );
  }

  Future<WorkspaceZipCreateReceipt> createWorkspaceZip({
    required WorkspaceZipCreateReview review,
  }) async {
    if (!supportsWorkspaceZipCreate) {
      throw UnsupportedError('ZIP creation is unavailable.');
    }
    final response = await requestMap('mobile.workspaceZip.create', {
      'workspaceId': review.workspaceId,
      'sourceDirectory': review.selection.directory,
      'roots': review.selection.requestRoots,
      'showHidden': review.selection.showHidden,
      'destinationDirectory': review.directory,
      'newName': review.name,
      'expectedToken': review.token,
      'confirmed': true,
    }, const Duration(minutes: 4));
    return review.verifyCreation(response);
  }

  Future<WorkspaceZipInventory> inspectWorkspaceZip({
    required String workspaceId,
    required MobileWorkspaceDirectoryEntry entry,
  }) async {
    if (!supportsWorkspaceZip || !canInspectWorkspaceZip(entry)) {
      throw UnsupportedError('ZIP preview is unavailable.');
    }
    final response = await requestMap('mobile.workspaceZip.inspect', {
      'workspaceId': workspaceId,
      'relativePath': entry.relativePath,
      'sizeBytes': entry.sizeBytes,
    }, const Duration(minutes: 2));
    if (response['workspaceId'] != workspaceId) {
      throw const FormatException('ZIP workspace differs');
    }
    return WorkspaceZipInventory.parse(response['inventory'], entry);
  }

  Future<WorkspaceZipDestinationReview> reviewWorkspaceZipDestination({
    required String workspaceId,
    required WorkspaceZipInventory inventory,
    required String directory,
    required String name,
  }) async {
    if (!supportsWorkspaceZip ||
        workspaceZipDestination(directory, name, inventory) == null) {
      throw ArgumentError('Invalid or unsupported ZIP destination.');
    }
    final response = await requestMap('mobile.workspaceZip.review', {
      'workspaceId': workspaceId,
      'relativePath': inventory.relativePath,
      'sizeBytes': inventory.sizeBytes,
      'sourceSha256': inventory.sha256,
      'destinationDirectory': directory,
      'newName': name,
    }, const Duration(minutes: 2));
    return WorkspaceZipDestinationReview.parse(
      response,
      workspaceId,
      inventory,
      directory,
      name,
    );
  }

  Future<String> extractWorkspaceZip({
    required WorkspaceZipDestinationReview review,
  }) async {
    if (!supportsWorkspaceZip) {
      throw UnsupportedError('ZIP extraction is unavailable.');
    }
    final response = await requestMap('mobile.workspaceZip.extract', {
      'workspaceId': review.workspaceId,
      'relativePath': review.inventory.relativePath,
      'sizeBytes': review.inventory.sizeBytes,
      'sourceSha256': review.inventory.sha256,
      'destinationDirectory': review.directory,
      'newName': review.name,
      'expectedToken': review.token,
      'confirmed': true,
    }, const Duration(minutes: 3));
    return review.verifyExtraction(response);
  }
}
