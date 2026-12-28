import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/app/touch_device.dart';
import 'package:flutter/material.dart';

const _fieldIcon = BoxConstraints(
  minWidth: AleraTokens.space32,
  minHeight: AleraTokens.space32,
);

/// The shared dark theme with what the desktop app adds for a mouse.
ThemeData buildAleraWebTheme() {
  final base = buildAleraMobileDarkTheme();
  final cursor = WidgetStateProperty.resolveWith<MouseCursor>(
    (states) => states.contains(WidgetState.disabled)
        ? SystemMouseCursors.basic
        : SystemMouseCursors.click,
  );
  ButtonStyle pointing(ButtonStyle? style) =>
      (style ?? const ButtonStyle()).copyWith(mouseCursor: cursor);
  return base.copyWith(
    inputDecorationTheme: base.inputDecorationTheme.copyWith(
      isDense: true,
      prefixIconConstraints: _fieldIcon,
      suffixIconConstraints: _fieldIcon,
    ),
    listTileTheme: base.listTileTheme.copyWith(mouseCursor: cursor),
    filledButtonTheme: .new(style: pointing(base.filledButtonTheme.style)),
    textButtonTheme: .new(style: pointing(base.textButtonTheme.style)),
    outlinedButtonTheme: .new(style: pointing(base.outlinedButtonTheme.style)),
    iconButtonTheme: .new(style: pointing(base.iconButtonTheme.style)),
    switchTheme: base.switchTheme.copyWith(mouseCursor: cursor),
    menuButtonTheme: .new(style: pointing(base.menuButtonTheme.style)),
    menuTheme: MenuThemeData(
      style: MenuStyle(
        backgroundColor: const WidgetStatePropertyAll(
          AleraTokens.surfaceElevated,
        ),
        shape: WidgetStatePropertyAll(
          RoundedRectangleBorder(
            borderRadius: .circular(AleraTokens.radiusLg),
            side: const BorderSide(color: AleraTokens.border),
          ),
        ),
      ),
    ),
    popupMenuTheme: base.popupMenuTheme.copyWith(
      menuPadding: const EdgeInsets.all(AleraTokens.space6),
      mouseCursor: cursor,
    ),
    // Holding opens the menu of a row there, which a tooltip would prevent.
    tooltipTheme: isTouchDevice
        ? base.tooltipTheme.copyWith(triggerMode: .manual)
        : null,
    scrollbarTheme: const ScrollbarThemeData(
      thumbColor: WidgetStatePropertyAll(AleraTokens.border),
      thickness: WidgetStatePropertyAll(AleraWebTokens.scrollbarThickness),
      radius: .circular(AleraTokens.space2),
    ),
  );
}
