import 'package:alera_mobile/remote_client.dart';
import 'package:alera_web/src/app/localization/web_language.dart';
import 'package:alera_web/src/app/localization/web_localizations.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// The language of this browser. Every name is in its own language.
class const LanguageChoice({super.key}) extends ConsumerWidget {
  @override
  Widget build(BuildContext context, WidgetRef ref) => DropdownButton(
    value: ref.watch(webLanguageProvider),
    isExpanded: true,
    onChanged: (language) {
      if (language != null) {
        ref.read(webLanguageProvider.notifier).choose(language);
      }
    },
    items: [
      for (final language in MobileAppLanguage.values)
        DropdownMenuItem(value: language, child: Tr(language.nativeName)),
    ],
  );
}
