import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_codex_workspace.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_thumbnail_loader.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// A large image is never downloaded by the phone. The screen only receives
/// the Host's bounded raster preview and deliberately does not request tiles
/// or originals on zoom.
class WorkspaceHostImagePreviewScreen extends ConsumerStatefulWidget {
  const WorkspaceHostImagePreviewScreen({
    super.key,
    required this.hostId,
    required this.entry,
    required this.preview,
    required this.isCurrent,
    this.onExport,
  });

  final String hostId;
  final MobileWorkspaceDirectoryEntry entry;
  final WorkspaceHostImagePreview preview;
  final bool Function() isCurrent;
  final Future<void> Function()? onExport;

  @override
  ConsumerState<WorkspaceHostImagePreviewScreen> createState() =>
      _WorkspaceHostImagePreviewScreenState();
}

class _WorkspaceHostImagePreviewScreenState
    extends ConsumerState<WorkspaceHostImagePreviewScreen> {
  late Future<MobileWorkspaceThumbnail> _pending;
  final _transform = TransformationController();

  @override
  void initState() {
    super.initState();
    _pending = _read();
  }

  Future<MobileWorkspaceThumbnail> _read() => loadHostWorkspaceThumbnail(
    widget.entry,
    widget.preview,
    maxEdge: 768,
    isCurrent: () => mounted && widget.isCurrent(),
  );

  void _retry() {
    if (!widget.isCurrent()) return;
    final next = _read();
    setState(() => _pending = next);
  }

  @override
  void dispose() {
    _transform.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    ref.watch(hostConnectionControllerProvider(widget.hostId));
    return Scaffold(
      appBar: AppBar(
        title: Text(widget.entry.name, overflow: TextOverflow.ellipsis),
        actions: [
          if (widget.onExport != null)
            IconButton(
              tooltip: mobileText(context, 'Download / export file'),
              icon: const Icon(Icons.download),
              onPressed: widget.isCurrent() ? widget.onExport : null,
            ),
          IconButton(
            tooltip: mobileText(context, 'Reset image zoom'),
            icon: const Icon(Icons.fit_screen_outlined),
            onPressed: widget.isCurrent()
                ? () => _transform.value = Matrix4.identity()
                : null,
          ),
        ],
      ),
      body: SafeArea(
        child: FutureBuilder<MobileWorkspaceThumbnail>(
          future: _pending,
          builder: (context, snapshot) {
            if (!widget.isCurrent()) {
              return const Center(
                child: MobileText(
                  'Connection or folder changed. Reopen the image.',
                ),
              );
            }
            if (snapshot.connectionState != ConnectionState.done) {
              return const Center(child: CircularProgressIndicator());
            }
            if (snapshot.hasError || !snapshot.hasData) {
              return Center(
                child: Padding(
                  padding: const EdgeInsets.all(16),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      const MobileText(
                        'Image preview unavailable. Refresh the folder if the file changed.',
                      ),
                      const SizedBox(height: 8),
                      OutlinedButton(
                        onPressed: _retry,
                        child: const MobileText('Retry preview'),
                      ),
                    ],
                  ),
                ),
              );
            }
            final image = snapshot.data!;
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Expanded(
                  child: InteractiveViewer(
                    transformationController: _transform,
                    minScale: 1,
                    maxScale: 5,
                    child: Center(
                      child: Image.memory(
                        image.bytes,
                        key: const ValueKey('large-host-image-preview'),
                        fit: BoxFit.contain,
                        errorBuilder: (_, _, _) =>
                            const Icon(Icons.broken_image_outlined),
                      ),
                    ),
                  ),
                ),
                Padding(
                  padding: const EdgeInsets.all(12),
                  child: MobileText(
                    '{width} × {height} px · {type}\nReduced Host preview, not the original image.',
                    values: {
                      'width': image.width,
                      'height': image.height,
                      'type': image.mimeType,
                    },
                    textAlign: TextAlign.center,
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ),
              ],
            );
          },
        ),
      ),
    );
  }
}
