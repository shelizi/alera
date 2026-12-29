import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/design_system/feedback/alera_toast.dart';
import 'package:alera/src/features/workbench/application/dropped_files.dart';
import 'package:flutter/widgets.dart';
import 'package:path/path.dart' as p;

/// Opens dropped files one after another, so the last one ends up in front,
/// and names everything that could not be opened in one message.
Future<void> openDroppedFiles(
  BuildContext context, {
  required String workspacePath,
  required List<String> paths,
  required Future<void> Function(DroppedFile file) open,
}) async {
  final translations = context.aleraLocalizations;
  final viewId = View.maybeOf(context)?.viewId;
  final plan = await planDroppedFiles(
    workspacePath: workspacePath,
    paths: paths,
  );
  final failed = <String>[];
  for (final file in plan.files) {
    try {
      await open(file);
    } catch (_) {
      failed.add(p.basename(file.path));
    }
  }
  final notes = <String>[
    for (final name in plan.missing)
      translations.translateTemplate('{name} was not found.', {'name': name}),
    for (final name in failed)
      translations.translateTemplate('{name} could not be opened.', {
        'name': name,
      }),
    if (plan.folders > 0)
      translations.translate(
        'Folders cannot be opened as tabs. Drop them on the Explorer to copy them into the project.',
      ),
    if (plan.overLimit > 0)
      translations.translateTemplate(
        'At most {count} files open at once. The rest were not opened.',
        {'count': '$maxDroppedFiles'},
      ),
  ];
  if (notes.isEmpty) return;
  const shown = 4;
  AleraToast.publish(
    message: [...notes.take(shown), if (notes.length > shown) '...'].join('\n'),
    tone: failed.isEmpty && plan.missing.isEmpty ? .info : .error,
    viewId: viewId,
  );
}
