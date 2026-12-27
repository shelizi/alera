import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

/// The desktop's compact input for a search or a filter. Escape
/// empties it, unless [escapeClears] leaves that key to the owner.
class const DenseField({
  super.key,
  required final TextEditingController controller,
  required final String hintText,
  required final ValueChanged<String> onChanged,
  final IconData icon = LucideIcons.search,
  final ValueChanged<String>? onSubmitted,
  final bool autofocus = false,
  final FocusNode? focusNode,
  final bool escapeClears = true,
}) extends StatelessWidget {
  void _clear() {
    controller.clear();
    onChanged('');
  }

  @override
  Widget build(BuildContext context) {
    final style = Theme.of(context).textTheme.bodySmall;
    OutlineInputBorder border(Color color) => OutlineInputBorder(
      borderRadius: .circular(AleraTokens.radiusLg),
      borderSide: BorderSide(color: color),
    );
    const slot = BoxConstraints(
      minWidth: AleraTokens.space24,
      minHeight: AleraWebTokens.denseFieldHeight,
    );
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: (_, event) {
        if (event is! KeyDownEvent || event.logicalKey != .escape) {
          return .ignored;
        }
        // In a dialog, Escape on an empty field closes the dialog.
        if (!escapeClears || controller.text.isEmpty) return .ignored;
        _clear();
        return .handled;
      },
      child: SizedBox(
        height: AleraWebTokens.denseFieldHeight,
        child: ListenableBuilder(
          listenable: controller,
          builder: (context, _) => TextField(
            controller: controller,
            autofocus: autofocus,
            focusNode: focusNode,
            onChanged: onChanged,
            onSubmitted: onSubmitted,
            textAlignVertical: .center,
            style: style?.copyWith(color: AleraTokens.foreground),
            decoration: InputDecoration(
              isDense: true,
              filled: true,
              fillColor: AleraTokens.surface,
              hintText: context.tr(hintText),
              hintStyle: style?.copyWith(color: AleraTokens.foregroundFaint),
              prefixIcon: Padding(
                padding: const EdgeInsets.only(
                  left: AleraTokens.space8,
                  right: AleraTokens.space4,
                ),
                child: Icon(
                  icon,
                  size: AleraWebTokens.iconMd,
                  color: AleraTokens.foregroundFaint,
                ),
              ),
              prefixIconConstraints: slot,
              suffixIcon: controller.text.isEmpty
                  ? null
                  : IconButton(
                      tooltip: context.tr('Clear'),
                      onPressed: _clear,
                      visualDensity: .compact,
                      padding: EdgeInsets.zero,
                      constraints: slot,
                      icon: const Icon(
                        LucideIcons.x,
                        size: AleraTokens.iconSm,
                        color: AleraTokens.foregroundFaint,
                      ),
                    ),
              suffixIconConstraints: slot,
              contentPadding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space8,
                vertical: AleraTokens.space16,
              ),
              border: border(AleraTokens.borderSubtle),
              enabledBorder: border(AleraTokens.borderSubtle),
              focusedBorder: border(AleraTokens.border),
            ),
          ),
        ),
      ),
    );
  }
}
