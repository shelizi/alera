import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/features/version/application/page_work.dart';
import 'package:alera_web/src/features/version/application/web_update.dart';
import 'package:alera_web/src/features/version/presentation/page_activity.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Wraps the whole app and says above it when the server has a newer build. It
/// takes its own row, so that it never covers what is under it.
class const WebUpdateBanner({
  super.key,
  required final OpenDialogs dialogs,
  required final Widget child,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<WebUpdateBanner> createState() => _WebUpdateBannerState();
}

class _WebUpdateBannerState extends ConsumerState<WebUpdateBanner> {
  late final void Function() _unwatch;

  /// Whether the user was told what reloading now would lose.
  bool _confirming = false;

  @override
  void initState() {
    super.initState();
    _unwatch = ref
        .read(pageWorkProvider)
        .watch(() => widget.dialogs.any || hasTypedText(), lost: false);
  }

  @override
  void dispose() {
    _unwatch();
    super.dispose();
  }

  void _update() {
    if (!_confirming && ref.read(pageWorkProvider).wouldLose) {
      setState(() => _confirming = true);
    } else {
      ref.read(webUpdateProvider.notifier).reload();
    }
  }

  @override
  Widget build(BuildContext context) {
    final newer = ref.watch(webUpdateProvider) != null;
    return Column(
      children: [
        if (newer) _strip(context) else const SizedBox.shrink(),
        Expanded(
          child: MediaQuery.removePadding(
            context: context,
            removeTop: newer,
            child: widget.child,
          ),
        ),
      ],
    );
  }

  Widget _strip(BuildContext context) => Material(
    color: AleraTokens.surfaceElevated,
    child: SafeArea(
      bottom: false,
      child: Padding(
        padding: const .symmetric(
          horizontal: AleraTokens.space12,
          vertical: AleraTokens.space4,
        ),
        child: Row(
          spacing: AleraTokens.space8,
          children: [
            Expanded(
              child: Tr(
                _confirming
                    ? 'Updating loses uploads and messages that were not sent.'
                    : 'A new version is available.',
              ),
            ),
            if (_confirming)
              TextButton(
                onPressed: () => setState(() => _confirming = false),
                child: const Tr('Cancel'),
              ),
            TextButton(
              onPressed: _update,
              child: Tr(_confirming ? 'Update Anyway' : 'Update Now'),
            ),
          ],
        ),
      ),
    ),
  );
}
