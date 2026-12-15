import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_editor_theme/alera_editor_theme.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_editor_theme_controller.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_theme.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

class MobileEditorThemeTile extends ConsumerStatefulWidget {
  const MobileEditorThemeTile({super.key});

  @override
  ConsumerState<MobileEditorThemeTile> createState() =>
      _MobileEditorThemeTileState();
}

class _MobileEditorThemeTileState extends ConsumerState<MobileEditorThemeTile> {
  bool _choosing = false;

  Future<void> _choose(String selected) async {
    if (_choosing) return;
    setState(() => _choosing = true);
    try {
      final next = await showDialog<String>(
        context: context,
        builder: (context) => SimpleDialog(
          title: const MobileText('Editor Theme'),
          children: [
            SimpleDialogOption(
              onPressed: () => Navigator.pop(context, mobileEditorSystemTheme),
              child: Row(
                children: [
                  const Expanded(child: MobileText('System (adaptive)')),
                  if (selected == mobileEditorSystemTheme)
                    const Icon(Icons.check),
                ],
              ),
            ),
            for (final entry in editorSyntaxThemeCatalog)
              SimpleDialogOption(
                onPressed: () => Navigator.pop(context, entry.name),
                child: Row(
                  children: [
                    Expanded(child: Text(entry.name)),
                    _ThemeSwatches(entry: entry),
                    if (selected == entry.name) const Icon(Icons.check),
                  ],
                ),
              ),
          ],
        ),
      );
      if (!mounted || next == null || next == selected) return;
      await ref.read(mobileEditorThemeControllerProvider.notifier).save(next);
    } on Object catch (error, stack) {
      Logger('MobileEditorThemeTile')
          .warning('Could not save editor theme', error, stack);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText('Could not save editor theme. Try again.'),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _choosing = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final prefs = ref.watch(mobileEditorThemeControllerProvider);
    final selected = prefs.value;
    return ListTile(
      leading: const Icon(Icons.palette_outlined),
      title: const MobileText('Editor Theme'),
      subtitle: Text(
        selected == mobileEditorSystemTheme
            ? mobileText(context, 'System (adaptive)')
            : selected ??
                  mobileText(
                    context,
                    prefs.hasError ? 'Settings unavailable' : 'Loading',
                  ),
      ),
      trailing: prefs.hasError
          ? IconButton(
              tooltip: mobileText(context, 'Retry editor theme'),
              icon: const Icon(Icons.refresh),
              onPressed: () =>
                  ref.invalidate(mobileEditorThemeControllerProvider),
            )
          : const Icon(Icons.chevron_right),
      onTap: selected == null || _choosing ? null : () => _choose(selected),
    );
  }
}

class _ThemeSwatches extends StatelessWidget {
  const _ThemeSwatches({required this.entry});
  final EditorSyntaxThemeEntry entry;

  @override
  Widget build(BuildContext context) => Container(
    padding: const EdgeInsets.all(AleraTokens.space4),
    decoration: BoxDecoration(
      color: entry.theme['root']?.backgroundColor,
      borderRadius: BorderRadius.circular(AleraTokens.space4),
    ),
    child: Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final scope in ['keyword', 'string', 'comment'])
          Container(
            width: 12,
            height: 12,
            margin: const EdgeInsets.symmetric(horizontal: 2),
            decoration: BoxDecoration(
              shape: BoxShape.circle,
              color: entry.theme[scope]?.color ?? entry.theme['root']?.color,
            ),
          ),
      ],
    ),
  );
}
