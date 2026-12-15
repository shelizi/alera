import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_editor_tab_size_controller.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_tab_size.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

class MobileEditorSettingsTile extends ConsumerStatefulWidget {
  const MobileEditorSettingsTile({super.key});

  @override
  ConsumerState<MobileEditorSettingsTile> createState() =>
      _MobileEditorSettingsTileState();
}

class _MobileEditorSettingsTileState
    extends ConsumerState<MobileEditorSettingsTile> {
  bool _saving = false;

  Future<void> _save(int value) async {
    if (_saving) return;
    setState(() => _saving = true);
    try {
      await ref
          .read(mobileEditorTabSizeControllerProvider.notifier)
          .save(value);
    } on Object catch (error, stack) {
      Logger('MobileEditorSettingsTile')
          .warning('Could not save editor preferences', error, stack);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText('Could not save Tab Size. Try again.'),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final settings = ref.watch(mobileEditorTabSizeControllerProvider);
    final value = settings.value;
    return ListTile(
      leading: const Icon(Icons.format_indent_increase),
      title: const MobileText('Tab Size'),
      subtitle: const MobileText('Editor indentation on this phone'),
      trailing: settings.hasError
          ? IconButton(
              tooltip: mobileText(context, 'Retry editor preferences'),
              onPressed: () =>
                  ref.invalidate(mobileEditorTabSizeControllerProvider),
              icon: const Icon(Icons.refresh),
            )
          : SizedBox(
              width: 112,
              child: AleraDropdownField<int>(
                value: value,
                hintText: mobileText(context, 'Loading'),
                enabled: value != null && !_saving,
                entries: [
                  for (
                    var size = minMobileEditorTabSize;
                    size <= maxMobileEditorTabSize;
                    size++
                  )
                    AleraDropdownFieldEntry(
                      value: size,
                      label: mobileText(context, '{size} spaces', {
                        'size': size,
                      }),
                    ),
                ],
                onChanged: _save,
              ),
            ),
    );
  }
}
