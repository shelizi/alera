import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/buttons/alera_icon_button.dart';
import 'package:alera/src/design_system/forms/alera_text_field.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:flutter/material.dart';

/// The controls above a page.
class const WebPreviewToolbar({
  super.key,
  required final TextEditingController address,
  required final FocusNode addressFocus,
  required final ValueChanged<String> onAddress,
  final bool loading = false,
  final VoidCallback? onBack,
  final VoidCallback? onForward,
  final VoidCallback? onReload,

  /// Null for a page that is no file of the workspace.
  final VoidCallback? onOpenSource,
  final VoidCallback? onOpenInBrowser,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SizedBox(
    height: AleraTokens.sidebarHeaderHeight,
    child: Padding(
      padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
      child: Row(
        children: <Widget>[
          AleraIconButton(
            key: const ValueKey('web-preview-back'),
            tooltip: 'Back',
            icon: AleraIcons.back,
            onPressed: onBack,
          ),
          const SizedBox(width: AleraTokens.space2),
          AleraIconButton(
            key: const ValueKey('web-preview-forward'),
            tooltip: 'Forward',
            icon: AleraIcons.forward,
            onPressed: onForward,
          ),
          const SizedBox(width: AleraTokens.space2),
          AleraIconButton(
            key: const ValueKey('web-preview-reload'),
            tooltip: 'Reload',
            icon: loading ? AleraIcons.loading : AleraIcons.refresh,
            onPressed: onReload,
          ),
          const SizedBox(width: AleraTokens.space8),
          Expanded(
            child: AleraTextField(
              key: const ValueKey('web-preview-address'),
              controller: address,
              focusNode: addressFocus,
              hintText: 'Address',
              dense: true,
              fillColor: AleraTokens.surfaceVariant,
              keyboardType: TextInputType.url,
              autocorrect: false,
              enableSuggestions: false,
              textActionsEnabled: false,
              onSubmitted: onAddress,
            ),
          ),
          const SizedBox(width: AleraTokens.space8),
          if (onOpenSource != null) ...<Widget>[
            AleraIconButton(
              key: const ValueKey('web-preview-source'),
              tooltip: 'Open Source',
              icon: AleraIcons.code,
              onPressed: onOpenSource,
            ),
            const SizedBox(width: AleraTokens.space2),
          ],
          AleraIconButton(
            key: const ValueKey('web-preview-external'),
            tooltip: 'Open in Default Browser',
            icon: AleraIcons.external,
            onPressed: onOpenInBrowser,
          ),
        ],
      ),
    ),
  );
}
