import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/design_system/forms/alera_dropdown_field.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_editor_autosave_controller.dart';
import 'package:alera_mobile/src/features/workbench/domain/mobile_editor_autosave_prefs.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

class MobileEditorAutosaveTile extends ConsumerStatefulWidget {
  const MobileEditorAutosaveTile({super.key});

  @override
  ConsumerState<MobileEditorAutosaveTile> createState() =>
      _MobileEditorAutosaveTileState();
}

class _MobileEditorAutosaveTileState
    extends ConsumerState<MobileEditorAutosaveTile> {
  bool _saving = false;

  Future<void> _save(MobileEditorAutosavePrefs prefs) async {
    if (_saving) return;
    setState(() => _saving = true);
    try {
      await ref
          .read(mobileEditorAutosaveControllerProvider.notifier)
          .save(prefs);
    } on Object catch (error, stack) {
      Logger('MobileEditorAutosaveTile')
          .warning('Could not save autosave preferences', error, stack);
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText('Could not save autosave settings. Try again.'),
          ),
        );
      }
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = ref.watch(mobileEditorAutosaveControllerProvider);
    final prefs = state.value;
    if (prefs == null) {
      return ListTile(
        title: const MobileText('Autosave'),
        subtitle: MobileText(
          state.hasError ? 'Settings unavailable' : 'Loading',
        ),
        trailing: state.hasError
            ? IconButton(
                tooltip: mobileText(context, 'Retry autosave preferences'),
                onPressed: () =>
                    ref.invalidate(mobileEditorAutosaveControllerProvider),
                icon: const Icon(Icons.refresh),
              )
            : null,
      );
    }
    return Column(
      children: [
        SwitchListTile(
          title: const MobileText('Autosave'),
          subtitle: const MobileText(
            'Save idle edits to the paired Host, with conflict protection. Off by default.',
          ),
          value: prefs.enabled,
          onChanged: _saving
              ? null
              : (enabled) => _save(prefs.copyWith(enabled: enabled)),
        ),
        ListTile(
          title: const MobileText('Autosave Delay'),
          subtitle: const MobileText('Idle seconds before saving'),
          trailing: SizedBox(
            width: 112,
            child: AleraDropdownField<int>(
              value: prefs.delaySeconds,
              enabled: !_saving && prefs.enabled,
              entries: [
                for (
                  var seconds = MobileEditorAutosavePrefs.minDelaySeconds;
                  seconds <= MobileEditorAutosavePrefs.maxDelaySeconds;
                  seconds++
                )
                  AleraDropdownFieldEntry(value: seconds, label: '$seconds s'),
              ],
              onChanged: (value) => _save(prefs.copyWith(delaySeconds: value)),
            ),
          ),
        ),
      ],
    );
  }
}
