import 'dart:async';
import 'dart:typed_data';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/providers.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera/src/features/workbench/application/workspace_git_branch_compare_cache.dart';
import 'package:alera/src/shared/infra/git/git_diff_models.dart';
import 'package:alera/src/shared/infra/git/git_exception.dart';
import 'package:alera/src/shared/infra/git/git_providers.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:pdfrx/pdfrx.dart';

typedef _ResolvedPdfPreviewSource = ({
  Uint8List? bytes,
  ResolvedWorkspaceFile? file,
});

/// Single-file PDF preview fallback shown inside a Git diff tab when a PDF
/// cannot be rendered as a text diff.
class const WorkspaceGitDiffPdfPreview({
  super.key,
  required final GitDiffFile file,
  required final String sourcePath,
  required final String workspacePath,
  final String? workspaceRelativePath,
  final String? commitOid,
  final String? parentOid,
  final WorkspaceGitBranchCompareCache? branchCompareCache,
  final VoidCallback? onOpenWithDefaultApplication,
  required final Widget fallback,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WorkspaceGitDiffPdfPreview> createState() =>
      _WorkspaceGitDiffPdfPreviewState();
}

class _WorkspaceGitDiffPdfPreviewState
    extends ConsumerState<WorkspaceGitDiffPdfPreview> {
  late final PdfViewerController _pdfController;
  _ResolvedPdfPreviewSource? _source;
  bool _loading = true;
  int _loadGeneration = 0;
  int? _pageNumber;
  int _pageCount = 0;
  double _zoom = 1.0;

  @override
  void initState() {
    super.initState();
    _pdfController = PdfViewerController()..addListener(_handleViewerChanged);
    unawaited(_load());
  }

  @override
  void didUpdateWidget(covariant WorkspaceGitDiffPdfPreview oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.file.path != widget.file.path ||
        oldWidget.file.oldPath != widget.file.oldPath ||
        oldWidget.file.area != widget.file.area ||
        oldWidget.file.status != widget.file.status ||
        oldWidget.sourcePath != widget.sourcePath ||
        oldWidget.workspacePath != widget.workspacePath ||
        oldWidget.workspaceRelativePath != widget.workspaceRelativePath ||
        oldWidget.commitOid != widget.commitOid ||
        oldWidget.parentOid != widget.parentOid) {
      unawaited(_load());
    }
  }

  @override
  void dispose() {
    _pdfController.removeListener(_handleViewerChanged);
    super.dispose();
  }

  Future<void> _load() async {
    final generation = ++_loadGeneration;
    setState(() {
      _loading = true;
      _source = null;
      _pageNumber = null;
      _pageCount = 0;
      _zoom = 1.0;
    });

    final oldSide = widget.file.status == GitChangeStatus.deleted;
    Uint8List? bytes;
    try {
      Future<Uint8List?> loadBytes() => ref
          .read(gitBackendProvider)
          .diffBlobBytes(
            path: widget.sourcePath,
            filePath: widget.file.path,
            oldPath: widget.file.oldPath,
            area: widget.commitOid == null ? widget.file.area : null,
            commitOid: widget.commitOid,
            parentOid: widget.parentOid,
            oldSide: oldSide,
          );
      final cache = widget.branchCompareCache;
      final commitOid = widget.commitOid;
      bytes = cache == null || commitOid == null
          ? await loadBytes()
          : await cache.blob(
              key: (
                widget.sourcePath,
                commitOid,
                widget.parentOid,
                widget.file.path,
                widget.file.oldPath,
              ),
              oldSide: oldSide,
              load: loadBytes,
            );
    } on GitException {
      bytes = null;
    } catch (_) {
      bytes = null;
    }

    ResolvedWorkspaceFile? resolvedFile;
    final relativePath = widget.workspaceRelativePath;
    if (bytes == null &&
        widget.commitOid == null &&
        widget.file.status != GitChangeStatus.deleted &&
        relativePath != null) {
      try {
        resolvedFile = await ref
            .read(workspaceFileServiceProvider)
            .resolveWorkspaceFilePath(
              workspacePath: widget.workspacePath,
              relativePath: relativePath,
            );
      } catch (_) {
        resolvedFile = null;
      }
    }

    if (!mounted || generation != _loadGeneration) return;
    setState(() {
      _loading = false;
      _source = (bytes: bytes, file: resolvedFile);
    });
  }

  void _handleViewerChanged() {
    if (!mounted || !_pdfController.isReady) return;
    final nextPageNumber = _pdfController.pageNumber;
    final nextPageCount = _pdfController.pageCount;
    final nextZoom = _pdfController.currentZoom;
    if (nextPageNumber == _pageNumber &&
        nextPageCount == _pageCount &&
        (nextZoom - _zoom).abs() < 0.005) {
      return;
    }
    setState(() {
      _pageNumber = nextPageNumber;
      _pageCount = nextPageCount;
      _zoom = nextZoom;
    });
  }

  Future<void> _zoomOut() async {
    if (_pdfController.isReady) {
      await _pdfController.zoomDown();
    }
  }

  Future<void> _zoomIn() async {
    if (_pdfController.isReady) {
      await _pdfController.zoomUp();
    }
  }

  PdfViewerParams _viewerParams() {
    return PdfViewerParams(
      backgroundColor: AleraTokens.bg,
      margin: AleraTokens.space16,
      loadingBannerBuilder: (_, _, _) =>
          const Center(child: CircularProgressIndicator()),
      errorBannerBuilder: (_, _, _, _) => widget.fallback,
      onViewerReady: (_, _) => _handleViewerChanged(),
    );
  }

  @override
  Widget build(BuildContext context) {
    if (_loading) {
      return const Center(child: CircularProgressIndicator());
    }
    final source = _source;
    final bytes = source?.bytes;
    final resolvedFile = source?.file;
    if (bytes == null && resolvedFile == null) {
      return widget.fallback;
    }

    final pageText = _pageCount > 0
        ? '${_pageNumber ?? 1} / $_pageCount'
        : '- / -';
    final zoomPercent = '${(_zoom * 100).round()}%';
    final openDefault = widget.onOpenWithDefaultApplication;
    final bannerMessage = widget.file.status == GitChangeStatus.deleted
        ? 'Binary file diff is not shown. Showing previous PDF preview.'
        : 'Binary file diff is not shown. Showing PDF preview.';

    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        DecoratedBox(
          decoration: const BoxDecoration(
            color: AleraTokens.surface,
            border: Border(bottom: BorderSide(color: AleraTokens.borderSubtle)),
          ),
          child: Padding(
            padding: const EdgeInsets.symmetric(
              horizontal: AleraTokens.space12,
              vertical: AleraTokens.space4,
            ),
            child: Row(
              children: <Widget>[
                Expanded(
                  child: Text(
                    context.tr(bannerMessage),
                    maxLines: 1,
                    overflow: .ellipsis,
                    style: Theme.of(context).textTheme.bodySmall
                        ?.copyWith(color: AleraTokens.foregroundMuted),
                  ),
                ),
                const SizedBox(width: AleraTokens.space8),
                Text(
                  pageText,
                  style: Theme.of(context).textTheme.labelSmall?.copyWith(
                    color: AleraTokens.foregroundMuted,
                    fontFamily: 'JetBrains Mono',
                  ),
                ),
                const SizedBox(width: AleraTokens.space8),
                AleraIconButton(
                  tooltip: context.tr('Zoom Out'),
                  icon: Icons.remove,
                  onPressed: _pageCount > 0
                      ? () => unawaited(_zoomOut())
                      : null,
                ),
                const SizedBox(width: AleraTokens.space4),
                Text(
                  zoomPercent,
                  style: Theme.of(context).textTheme.labelSmall?.copyWith(
                    color: AleraTokens.foregroundMuted,
                    fontFamily: 'JetBrains Mono',
                  ),
                ),
                const SizedBox(width: AleraTokens.space4),
                AleraIconButton(
                  tooltip: context.tr('Zoom In'),
                  icon: Icons.add,
                  onPressed: _pageCount > 0 ? () => unawaited(_zoomIn()) : null,
                ),
                if (openDefault != null) ...<Widget>[
                  const SizedBox(width: AleraTokens.space8),
                  TextButton.icon(
                    onPressed: openDefault,
                    icon: const Icon(AleraIcons.external, size: 16),
                    label: Text(context.tr('Open with Default Application')),
                  ),
                ],
              ],
            ),
          ),
        ),
        Expanded(
          child: bytes != null
              ? PdfViewer.data(
                  bytes,
                  key: ValueKey<Object>((
                    widget.sourcePath,
                    widget.commitOid,
                    widget.parentOid,
                    widget.file.area,
                    widget.file.status,
                    widget.file.path,
                    bytes.length,
                  )),
                  sourceName:
                      '${widget.sourcePath}:${widget.commitOid ?? widget.file.area.key}:${widget.file.path}',
                  controller: _pdfController,
                  params: _viewerParams(),
                )
              : PdfViewer.file(
                  resolvedFile!.path,
                  key: ValueKey<String>(
                    '${resolvedFile.path}:${resolvedFile.modifiedMicros}:${resolvedFile.length}',
                  ),
                  controller: _pdfController,
                  params: _viewerParams(),
                ),
        ),
      ],
    );
  }
}
