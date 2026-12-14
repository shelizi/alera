import 'package:alera_editor_theme/alera_editor_theme.dart';

const mobileEditorSystemTheme = 'System';

String normalizeMobileEditorTheme(String? value) =>
    editorSyntaxThemeEntryForName(value ?? '')?.name ?? mobileEditorSystemTheme;
