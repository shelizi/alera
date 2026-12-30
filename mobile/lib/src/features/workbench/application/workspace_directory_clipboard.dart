import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_duplicate.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_text_preview.dart';

/// What Paste would use. One directory browser has one, whatever was copied or
/// cut, and it is only valid for the connection it came from.
abstract class WorkspaceClipboard {
  MobileRuntimeClient get source;
  String get relativePath;
  bool get cut;
  bool canPasteInto(String directory);
}

class WorkspaceFolderClipboard implements WorkspaceClipboard {
  const WorkspaceFolderClipboard(
    this.source,
    this.selection, {
    required this.cut,
  });
  @override
  final MobileRuntimeClient source;
  final MobileWorkspaceDirectoryRelocationReview selection;
  @override
  String get relativePath => selection.relativePath;
  @override
  final bool cut;

  @override
  bool canPasteInto(String directory) {
    if (cut
        ? !source.supportsWorkspaceDirectoryRelocate
        : !source.supportsWorkspaceDirectoryCopy) {
      return false;
    }
    final original = relativePath.toLowerCase();
    final parent = directory.toLowerCase();
    if (parent == original || parent.startsWith('$original/')) return false;
    if (!cut) return true;
    try {
      workspaceCopyPath(relativePath, directory, relativePath.split('/').last);
      return true;
    } on ArgumentError {
      return false;
    }
  }
}

class WorkspaceFileCutClipboard implements WorkspaceClipboard {
  const WorkspaceFileCutClipboard(this.source, this.selection);
  @override
  final MobileRuntimeClient source;
  final MobileWorkspaceRegularMoveSource selection;
  @override
  String get relativePath => selection.relativePath;
  @override
  bool get cut => true;

  @override
  bool canPasteInto(String directory) {
    if (!source.supportsWorkspaceRegularMove) return false;
    try {
      final destination = workspaceCopyPath(
        relativePath,
        directory,
        relativePath.split('/').last,
      );
      return destination.toLowerCase() != relativePath.toLowerCase();
    } on ArgumentError {
      return false;
    }
  }
}

class WorkspaceFileCopyClipboard implements WorkspaceClipboard {
  const WorkspaceFileCopyClipboard(this.source, this.selection);
  @override
  final MobileRuntimeClient source;
  final MobileWorkspaceRegularMoveSource selection;
  @override
  String get relativePath => selection.relativePath;
  @override
  bool get cut => false;
  @override
  bool canPasteInto(String directory) => source.supportsWorkspaceRegularCopy;
}

class WorkspaceTextClipboard implements WorkspaceClipboard {
  const WorkspaceTextClipboard(this.source, this.preview, {required this.cut});
  @override
  final MobileRuntimeClient source;
  final MobileWorkspaceTextPreview preview;
  @override
  final bool cut;
  @override
  String get relativePath => preview.relativePath;

  @override
  bool canPasteInto(String directory) {
    if (!cut) return source.supportsWorkspaceTextCreate;
    if (!source.supportsWorkspaceTextMove) return false;
    try {
      workspaceCopyPath(
        preview.relativePath,
        directory,
        preview.relativePath.split('/').last,
      );
      return true;
    } on ArgumentError {
      return false;
    }
  }
}

class WorkspaceBatchClipboard implements WorkspaceClipboard {
  WorkspaceBatchClipboard(
    this.source,
    List<WorkspaceClipboard> entries, {
    required this.cut,
  }) : entries = List.unmodifiable(entries);

  @override
  final MobileRuntimeClient source;
  final List<WorkspaceClipboard> entries;
  @override
  final bool cut;
  @override
  String get relativePath => entries.first.relativePath;
  @override
  bool canPasteInto(String directory) =>
      entries.every((item) => item.canPasteInto(directory));
}
