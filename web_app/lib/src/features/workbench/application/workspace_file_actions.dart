import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/features/workbench/application/terminal_transfer.dart';

/// The folder and the name of [path].
(String folder, String name) splitPath(String path) {
  final split = path.lastIndexOf('/');
  return split < 0
      ? ('', path)
      : (path.substring(0, split), path.substring(split + 1));
}

/// Whether [path] can be written inside the workspace.
bool isSafeWorkspacePath(String path) =>
    path.split('/').every(isSafeMobileWorkspaceFileName);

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

  bool canMove(MobileWorkspaceDirectoryEntry entry) => entry.isDirectory
      ? client.supportsWorkspaceDirectoryRelocate
      : client.supportsWorkspaceRegularMove &&
            client.supportsWorkspaceRegularRename;

  bool canCopy(MobileWorkspaceDirectoryEntry entry) => entry.isDirectory
      ? client.supportsWorkspaceDirectoryCopy
      : client.supportsWorkspaceRegularCopy;

  /// Moves the entry to the path [to] and returns it.
  Future<String> move(MobileWorkspaceDirectoryEntry entry, String to) async {
    final (folder, name) = splitPath(to);
    if (folder == splitPath(entry.relativePath).$1) return rename(entry, name);
    if (entry.isDirectory) {
      return client.relocateWorkspaceDirectory(
        await client.reviewWorkspaceDirectoryRelocation(
          source: await client.selectWorkspaceDirectoryRelocation(
            workspaceId: workspaceId,
            relativePath: entry.relativePath,
          ),
          destinationDirectory: folder,
          newName: name,
        ),
      );
    }
    if (name != entry.name) {
      // The Host moves a file under its own name only.
      throw StateError('Move the file first, then rename it.');
    }
    return client.moveWorkspaceRegularFile(
      await client.reviewWorkspaceRegularMove(
        source: await client.selectWorkspaceRegularMove(
          workspaceId: workspaceId,
          relativePath: entry.relativePath,
        ),
        destinationDirectory: folder,
      ),
    );
  }

  /// Copies the entry to the path [to] and returns it.
  Future<String> copy(MobileWorkspaceDirectoryEntry entry, String to) async {
    final (folder, name) = splitPath(to);
    if (entry.isDirectory) {
      return client.copyWorkspaceDirectory(
        await client.reviewWorkspaceDirectoryCopy(
          source: await client.selectWorkspaceDirectoryCopy(
            workspaceId: workspaceId,
            relativePath: entry.relativePath,
          ),
          destinationDirectory: folder,
          newName: name,
        ),
      );
    }
    return client.copyWorkspaceRegularFile(
      await client.reviewWorkspaceRegularCopy(
        source: await client.selectWorkspaceRegularCopy(
          workspaceId: workspaceId,
          relativePath: entry.relativePath,
        ),
        destinationDirectory: folder,
        newName: name,
      ),
    );
  }

  /// Uploads [files] into [folder], one after the other.
  Future<void> upload(
    String folder,
    List<LocalFile> files, {
    required bool Function() isCurrent,
  }) async {
    // Checked first, so that one bad file does not leave half of them uploaded.
    for (final file in files) {
      if (!isSafeMobileWorkspaceFileName(file.name)) {
        throw LocalizedError('{name} cannot be used as a file name.', {
          'name': file.name,
        });
      }
      if (file.size > maxMobileWorkspaceUploadBytes) {
        throw LocalizedError('{name} is larger than 64 MiB.', {
          'name': file.name,
        });
      }
    }
    for (final file in files) {
      await client.uploadWorkspaceFile(
        review: await client.reviewWorkspaceUpload(
          workspaceId: workspaceId,
          relativeDirectory: folder,
          name: file.name,
          sizeBytes: file.size,
        ),
        openRead: file.read,
        isCurrent: isCurrent,
      );
    }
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
