/// Reviewed, create-only mobile workspace import. The token is scoped to
/// this Host connection, workspace instance, exact path and source length.
const mobileWorkspaceUploadCapability = 'mobileWorkspaceUploadV1';
const maxMobileWorkspaceUploadBytes = 64 * 1024 * 1024;
const mobileWorkspaceUploadChunkBytes = 256 * 1024;
const maxMobileWorkspaceBatchUploadFiles = 50;
const maxMobileWorkspaceBatchUploadBytes = 256 * 1024 * 1024;

class const MobileWorkspaceUploadReview({
  required final String workspaceId,
  required final String relativeDirectory,
  required final String name,
  required final int sizeBytes,
  required final String token,
}) {
  String get relativePath =>
      relativeDirectory.isEmpty ? name : '$relativeDirectory/$name';
}

class const MobileWorkspaceUploadReceipt({
  required final String relativePath,
  required final int sizeBytes,
  required final String sha256,
});

class WorkspaceUploadCancelled implements Exception {
  const WorkspaceUploadCancelled();
}

/// Completion was sent but not definitively acknowledged. Refresh; never
/// automatically retry, overwrite, or remove a possibly published file.
class WorkspaceUploadUnconfirmed implements Exception {
  const WorkspaceUploadUnconfirmed();
}
