import 'package:alera_management_ui/alera_management_ui.dart'
    show ManagementSpinner;
import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/prompt_dialogs.dart';
import 'package:alera_web/src/features/account/application/web_account_controller.dart';
import 'package:alera_web/src/features/workbench/application/host_connection.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:riverpod_annotation/riverpod_annotation.dart';

part 'image_document.g.dart';

final _pictures = RegExp(r'\.(png|jpe?g|gif|webp|bmp)$', caseSensitive: false);

bool isPicture(String path) => _pictures.hasMatch(path);

/// A picture of the workspace, made smaller by the Host.
@Riverpod(retry: neverRetry)
Future<MobileWorkspaceImageReceipt> workspaceImage(
  Ref ref,
  String runtimeId,
  String workspaceId,
  String path,
) async {
  final client = await ref.watch(hostConnectionProvider(runtimeId).future);
  final split = path.lastIndexOf('/');
  final folder = await ref.watch(
    workspaceDirectoryProvider(
      runtimeId,
      workspaceId,
      split < 0 ? '' : path.substring(0, split),
    ).future,
  );
  return client.previewWorkspaceImage(
    workspaceId: workspaceId,
    entry: folder.firstWhere(
      (entry) => entry.relativePath == path,
      orElse: () => throw StateError('This picture no longer exists.'),
    ),
    maxEdge: 768,
  );
}

class const ImageDocument({
  super.key,
  required final String runtimeId,
  required final String workspaceId,
  required final String path,
}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) =>
      switch (ref.watch(workspaceImageProvider(runtimeId, workspaceId, path))) {
        AsyncValue(isLoading: false, error: final error?) => AleraEmptyState(
          message: context.tr(errorText(error)),
        ),
        AsyncValue(value: final image?) => Column(
          children: [
            Expanded(
              child: InteractiveViewer(
                child: Center(child: Image.memory(image.bytes)),
              ),
            ),
            Padding(
              padding: const EdgeInsets.all(AleraTokens.space8),
              child: Text(
                image.width == image.previewWidth
                    ? '${image.width} x ${image.height}'
                    : context.tr('{width} x {height}, shown smaller', {
                        'width': image.width,
                        'height': image.height,
                      }),
              ),
            ),
          ],
        ),
        _ => const Center(child: ManagementSpinner.indeterminate()),
      };
}
