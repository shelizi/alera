import 'package:alera_mobile/remote_client.dart';

/// Creates, renames and deletes entries of one workspace.
class const WorkspaceFileActions({
  required final MobileRuntimeClient client,
  required final String workspaceId,
}) {
  bool canRename(MobileWorkspaceDirectoryEntry entry) => entry.isDirectory
      ? client.supportsWorkspaceDirectoryRelocate
      : client.supportsWorkspaceRegularRename;

  // The Host refuses to replace an existing entry in all of these.

  Future<MobileWorkspaceTextSaveResult> createFile(
    String folder,
    String name,
  ) => client.createWorkspaceText(
    workspaceId: workspaceId,
    relativePath: folder.isEmpty ? name : '$folder/$name',
    text: '',
  );

  Future<String> createFolder(String folder, String name) =>
      client.createWorkspaceDirectory(
        workspaceId: workspaceId,
        relativeDirectory: folder,
        name: name,
      );

  /// Returns the new path.
  Future<String> rename(
    MobileWorkspaceDirectoryEntry entry,
    String name,
  ) async {
    final path = entry.relativePath;
    if (!entry.isDirectory) {
      return client.renameWorkspaceRegularFile(
        await client.reviewWorkspaceRegularRename(
          workspaceId: workspaceId,
          relativePath: path,
          newName: name,
        ),
      );
    }
    final split = path.lastIndexOf('/');
    return client.relocateWorkspaceDirectory(
      await client.reviewWorkspaceDirectoryRelocation(
        source: await client.selectWorkspaceDirectoryRelocation(
          workspaceId: workspaceId,
          relativePath: path,
        ),
        destinationDirectory: split < 0 ? '' : path.substring(0, split),
        newName: name,
      ),
    );
  }

  /// What [delete] would take away. The Host refuses if that changes meanwhile.
  Future<MobileWorkspaceNativeTrashReview> reviewDelete(
    MobileWorkspaceDirectoryEntry entry,
  ) => client.reviewWorkspaceNativeTrash(
    workspaceId: workspaceId,
    relativePath: entry.relativePath,
    isDirectory: entry.isDirectory,
  );

  /// Moves the entry to the Host's recovery store, often on another drive.
  Future<MobileWorkspaceTrashEntry> delete(
    MobileWorkspaceNativeTrashReview review,
  ) => client.moveWorkspaceNativeToTrash(
    review,
    allowCrossVolume: client.supportsWorkspaceCrossVolumeTrash,
  );

  /// Newest first.
  Future<List<MobileWorkspaceTrashEntry>> deleted() async =>
      [...(await client.listWorkspaceNativeTrash(workspaceId)).items]
        ..sort((a, b) => b.deletedAtMs.compareTo(a.deletedAtMs));

  Future<void> restore(MobileWorkspaceTrashEntry item) =>
      client.restoreWorkspaceNativeFromTrash(
        workspaceId: workspaceId,
        item: item,
        allowCrossVolume: client.supportsWorkspaceCrossVolumeTrash,
      );
}
