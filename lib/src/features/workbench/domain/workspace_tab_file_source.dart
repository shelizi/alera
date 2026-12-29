import 'package:alera/src/features/workbench/domain/workspace.dart';
import 'package:alera/src/features/workbench/domain/workspace_tab_record.dart';
import 'package:path/path.dart' as p;

/// Where the file of a tab is read from. A file outside the project is read
/// relative to its own folder, so nothing else on the disk becomes reachable.
typedef WorkspaceTabFileSource = ({String rootPath, String relativePath});

WorkspaceTabFileSource? workspaceTabFileSource(
  Workspace workspace,
  WorkspaceTabRecord tab,
) {
  if (tab.externalFilePath case final external?) {
    return (rootPath: p.dirname(external), relativePath: p.basename(external));
  }
  final relativePath = tab.filePath;
  return relativePath == null
      ? null
      : (rootPath: workspace.path, relativePath: relativePath);
}
