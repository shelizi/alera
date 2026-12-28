import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/workspace_file_bytes.dart';
import 'package:alera_web/src/features/workbench/presentation/document_pane.dart';
import 'package:alera_web/src/features/workbench/presentation/icon_action.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:pdfrx/pdfrx.dart';

bool isPdf(String path) => path.toLowerCase().endsWith('.pdf');

/// A PDF of the workspace, drawn by the viewer the desktop uses.
class const PdfDocument({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final String path,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<PdfDocument> createState() => _PdfDocumentState();
}

class _PdfDocumentState extends ConsumerState<PdfDocument> {
  final _viewer = PdfViewerController();
  int? _page;
  int? _pages;

  Widget _action(String tooltip, IconData icon, VoidCallback onPressed) =>
      IconAction(
        tooltip: tooltip,
        icon: icon,
        size: AleraWebTokens.iconButtonSize,
        onPressed: _pages == null ? null : onPressed,
      );

  @override
  Widget build(BuildContext context) => documentContent(
    ref.watch(
      workspaceFileBytesProvider(
        widget.runtimeId,
        widget.workspaceId,
        widget.path,
      ),
    ),
    (bytes) => Column(
      children: [
        Expanded(
          child: PdfViewer.data(
            bytes,
            key: ObjectKey(bytes),
            sourceName:
                '${widget.runtimeId}/${widget.workspaceId}/${widget.path}/'
                '${identityHashCode(bytes)}',
            controller: _viewer,
            params: PdfViewerParams(
              backgroundColor: AleraTokens.bg,
              onViewerReady: (document, controller) => setState(() {
                _pages = document.pages.length;
                _page = controller.pageNumber;
              }),
              onPageChanged: (page) => setState(() => _page = page),
              errorBannerBuilder: (context, _, _, _) => AleraEmptyState(
                message: context.tr('This PDF cannot be opened.'),
              ),
            ),
          ),
        ),
        const Divider(height: 1, color: AleraTokens.borderSubtle),
        SizedBox(
          height: AleraWebTokens.denseFieldHeight,
          child: Row(
            mainAxisAlignment: .center,
            children: [
              _action('Zoom Out', LucideIcons.zoomOut, _viewer.zoomDown),
              _action('Zoom In', LucideIcons.zoomIn, _viewer.zoomUp),
              const SizedBox(width: AleraTokens.space12),
              Text('${_page ?? '-'} / ${_pages ?? '-'}'),
            ],
          ),
        ),
      ],
    ),
  );
}
