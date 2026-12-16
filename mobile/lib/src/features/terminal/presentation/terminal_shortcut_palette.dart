import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_shortcut_builder.dart';
import 'package:flutter/material.dart';

/// A one-shot chord picker. It never changes the persisted Quick Key layout.
Future<TerminalShortcutBuildResult?> showTerminalShortcutPalette(
  BuildContext context,
) => showModalBottomSheet<TerminalShortcutBuildResult>(
  context: context,
  isScrollControlled: true,
  useSafeArea: true,
  showDragHandle: true,
  builder: (_) => const _ShortcutPalette(),
);

class _ShortcutPalette extends StatefulWidget {
  const _ShortcutPalette();
  @override
  State<_ShortcutPalette> createState() => _ShortcutPaletteState();
}

class _ShortcutPaletteState extends State<_ShortcutPalette> {
  final _modifiers = <TerminalShortcutModifier>{};
  String? _key;

  TerminalShortcutBuildResult? get _binding => _key == null
      ? null
      : buildTerminalShortcutKey(
          TerminalShortcutBinding(key: _key!, modifiers: _modifiers),
        );

  Widget _keyButton(String key) => ChoiceChip(
    key: ValueKey('shortcut-palette-$key'),
    label: Text(
      terminalShortcutSpecialKeyLabel(key).length == 1
          ? terminalShortcutSpecialKeyLabel(key).toUpperCase()
          : terminalShortcutSpecialKeyLabel(key),
    ),
    selected: _key == key,
    onSelected: (selected) => setState(() => _key = selected ? key : null),
    materialTapTargetSize: MaterialTapTargetSize.padded,
    visualDensity: VisualDensity.standard,
  );

  @override
  Widget build(BuildContext context) {
    final binding = _binding;
    return SafeArea(
      top: false,
      child: SizedBox(
        height: MediaQuery.sizeOf(context).height * .72,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 16),
              child: MobileText(
                'Send terminal shortcut',
                style: Theme.of(context).textTheme.titleLarge,
              ),
            ),
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 4),
              child: Wrap(
                spacing: 8,
                children: [
                  for (final modifier in TerminalShortcutModifier.values)
                    FilterChip(
                      label: Text(switch (modifier) {
                        TerminalShortcutModifier.ctrl => 'Ctrl',
                        TerminalShortcutModifier.alt => 'Alt',
                        TerminalShortcutModifier.shift => 'Shift',
                      }),
                      selected: _modifiers.contains(modifier),
                      onSelected: (selected) => setState(() {
                        if (selected) {
                          _modifiers.add(modifier);
                        } else {
                          _modifiers.remove(modifier);
                        }
                      }),
                      materialTapTargetSize: MaterialTapTargetSize.padded,
                      visualDensity: VisualDensity.standard,
                    ),
                ],
              ),
            ),
            const Divider(height: 1),
            Expanded(
              child: ListView(
                padding: const EdgeInsets.all(12),
                children: [
                  const MobileText('Special keys'),
                  Wrap(
                    spacing: 8,
                    children: [
                      for (final key in terminalShortcutSpecialKeys)
                        _keyButton(key),
                    ],
                  ),
                  const SizedBox(height: 8),
                  const MobileText('Characters'),
                  Wrap(
                    spacing: 8,
                    children: [
                      for (final key
                          in 'abcdefghijklmnopqrstuvwxyz0123456789'.split(''))
                        _keyButton(key),
                      for (final key in const [
                        '`',
                        '-',
                        '=',
                        '[',
                        ']',
                        '\\',
                        ';',
                        "'",
                        ',',
                        '.',
                        '/',
                      ])
                        _keyButton(key),
                    ],
                  ),
                ],
              ),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(12, 4, 12, 12),
              child: FilledButton.icon(
                onPressed: binding == null
                    ? null
                    : () => Navigator.of(context).pop(binding),
                icon: const Icon(Icons.keyboard_return),
                label: Text(
                  binding == null
                      ? mobileText(context, 'Choose a key')
                      : mobileText(context, 'Send {key}', {
                          'key': binding.label,
                        }),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
