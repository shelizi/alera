import 'package:alera_mobile/src/features/runtime/domain/mobile_workspace_upload.dart';
import 'package:alera_mobile/src/features/workbench/infra/prompt_file_picker.dart';
import 'package:file_selector/file_selector.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

abstract interface class WorkspaceBatchFilePicker {
  Future<List<PromptFile>> pickFiles();
}

class WorkspaceBatchSelectionLimit implements Exception {
  const WorkspaceBatchSelectionLimit();
}

class FileSelectorWorkspaceBatchPicker implements WorkspaceBatchFilePicker {
  const FileSelectorWorkspaceBatchPicker();

  @override
  Future<List<PromptFile>> pickFiles() async {
    final files = await openFiles();
    if (files.length > maxMobileWorkspaceBatchUploadFiles) {
      throw const WorkspaceBatchSelectionLimit();
    }
    // Only query names and lengths. The source bytes are not read until a
    // reviewed destination is explicitly confirmed.
    return List.unmodifiable([
      for (final file in files)
        PromptFile(
          name: file.name,
          sizeBytes: await file.length(),
          openRead: file.openRead,
        ),
    ]);
  }
}

final workspaceBatchFilePickerProvider = Provider<WorkspaceBatchFilePicker>(
  (_) => const FileSelectorWorkspaceBatchPicker(),
);
