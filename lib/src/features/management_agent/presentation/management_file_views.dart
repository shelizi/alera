import 'dart:io';
import 'dart:typed_data';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/workbench/application/workspace_file_preview_kind.dart';
import 'package:alera/src/features/workbench/application/workspace_image_decoding.dart';
import 'package:alera/src/features/workbench/presentation/workspace_merman_viewer_surface.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path/path.dart' as p;
import 'package:pdfrx/pdfrx.dart';

/// What the workbench can show besides common pictures and text, for a file
/// that belongs to no worktree. Null for anything else.
Widget? managementFileView(String path) {
  if (isWorkspacePdfFilePath(path)) {
    return PdfViewer.file(
      path,
      params: PdfViewerParams(
        backgroundColor: AleraTokens.bg,
        margin: AleraTokens.space16,
        errorBannerBuilder: (_, _, _, _) => const _Failed(),
      ),
    );
  }
  if (isWorkspaceMermanFilePath(path)) {
    return _Loaded(
      load: (ref) async {
        final rendered = await ref
            .read(workspaceFileServiceProvider)
            .renderMermanWorkspaceFile(
              workspacePath: p.dirname(path),
              relativePath: p.basename(path),
            );
        return WorkspaceMermanCanvas(rendered: rendered);
      },
    );
  }
  if (isWorkspaceIcoFilePath(path)) {
    return _Loaded(
      load: (_) async {
        final Uint8List picture = await compute(
          decodeWorkspaceIcoToPngBytes,
          await File(path).readAsBytes(),
        );
        return Center(child: Image.memory(picture));
      },
    );
  }
  return null;
}

class _Loaded extends ConsumerStatefulWidget {
  const _Loaded({required this.load});
  final Future<Widget> Function(WidgetRef ref) load;

  @override
  ConsumerState<_Loaded> createState() => _LoadedState();
}

class _LoadedState extends ConsumerState<_Loaded> {
  late final Future<Widget> _view = widget.load(ref);

  @override
  Widget build(BuildContext context) => FutureBuilder(
    future: _view,
    builder: (context, loaded) =>
        loaded.data ??
        (loaded.hasError
            ? const _Failed()
            : const Center(child: CircularProgressIndicator())),
  );
}

class _Failed extends StatelessWidget {
  const _Failed();

  @override
  Widget build(BuildContext context) =>
      Center(child: Text(context.tr('The file could not be opened.')));
}
