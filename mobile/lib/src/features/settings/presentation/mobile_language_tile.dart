import 'package:alera_mobile/src/app/localization/mobile_language_controller.dart';
import 'package:alera_mobile/src/app/localization/mobile_locale.dart';
import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class MobileLanguageTile extends ConsumerStatefulWidget {
  const MobileLanguageTile({super.key});
  @override
  ConsumerState<MobileLanguageTile> createState() => _MobileLanguageTileState();
}

class _MobileLanguageTileState extends ConsumerState<MobileLanguageTile> {
  bool _choosing = false;

  Future<void> _choose(MobileAppLanguage selected) async {
    if (_choosing) return;
    setState(() => _choosing = true);
    try {
      final choice = await showDialog<MobileAppLanguage>(
        context: context,
        builder: (context) => SimpleDialog(
          title: const MobileText('App Language'),
          children: [
            for (final language in MobileAppLanguage.values)
              SimpleDialogOption(
                onPressed: () => Navigator.pop(context, language),
                child: Row(
                  children: [
                    Expanded(
                      child: language == MobileAppLanguage.system
                          ? const MobileText('Follow System')
                          : Text(language.nativeName),
                    ),
                    if (language == selected) const Icon(Icons.check),
                  ],
                ),
              ),
          ],
        ),
      );
      if (!mounted || choice == null || choice == selected) return;
      await ref.read(mobileLanguageControllerProvider.notifier).select(choice);
    } on Object {
      // The controller records the underlying persistence failure.
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText('Could not save language. Try again.'),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _choosing = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = ref.watch(mobileLanguageControllerProvider);
    final value = state.value;
    return ListTile(
      leading: const Icon(Icons.language),
      title: const MobileText('App Language'),
      subtitle: state.hasError
          ? const MobileText('Settings unavailable')
          : value == null
          ? const MobileText('Loading')
          : value == MobileAppLanguage.system
          ? const MobileText('Follow System')
          : Text(value.nativeName),
      trailing: state.hasError
          ? IconButton(
              tooltip: mobileText(context, 'Retry'),
              onPressed: () => ref.invalidate(mobileLanguageControllerProvider),
              icon: const Icon(Icons.refresh),
            )
          : const Icon(Icons.chevron_right),
      onTap: value == null || state.isLoading || _choosing
          ? null
          : () => _choose(value),
    );
  }
}
