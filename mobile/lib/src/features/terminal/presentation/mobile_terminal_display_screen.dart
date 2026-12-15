import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/terminal/application/mobile_terminal_display_controller.dart';
import 'package:alera_mobile/src/features/terminal/domain/mobile_terminal_display_prefs.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Preview locally; apply once to avoid reflowing a live PTY for every
/// intermediate slider position. Cancel/back never changes the Host.
class MobileTerminalDisplayScreen extends ConsumerStatefulWidget {
  const MobileTerminalDisplayScreen({super.key});

  @override
  ConsumerState<MobileTerminalDisplayScreen> createState() =>
      _MobileTerminalDisplayScreenState();
}

class _MobileTerminalDisplayScreenState
    extends ConsumerState<MobileTerminalDisplayScreen> {
  MobileTerminalDisplayPrefs? _draft;
  bool _saving = false;

  Future<void> _save(MobileTerminalDisplayPrefs prefs) async {
    if (_saving) return;
    setState(() => _saving = true);
    try {
      await ref
          .read(mobileTerminalDisplayControllerProvider.notifier)
          .save(prefs);
      if (mounted) {
        setState(() => _saving = false);
        // PopScope rebuilds before navigation so an acknowledged save can exit.
        await WidgetsBinding.instance.endOfFrame;
        if (mounted && ModalRoute.of(context)?.isCurrent == true) {
          Navigator.pop(context);
        }
      }
    } on Object {
      if (mounted) {
        setState(() => _saving = false);
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: MobileText('Could not save display settings. Try again.'),
          ),
        );
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final current = ref.watch(mobileTerminalDisplayControllerProvider);
    final saved = current.value;
    final prefs = _draft ?? saved;
    return PopScope(
      canPop: !_saving,
      child: Scaffold(
        appBar: AppBar(
          title: const MobileText('Terminal display'),
          actions: [
            if (prefs != null)
              IconButton(
                tooltip: mobileText(context, 'Reset terminal display'),
                onPressed: _saving
                    ? null
                    : () => setState(
                        () => _draft = MobileTerminalDisplayPrefs.defaults,
                      ),
                icon: const Icon(Icons.restart_alt),
              ),
          ],
        ),
        body: SafeArea(
          child: prefs == null
              ? Center(
                  child: current.hasError
                      ? Column(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            const MobileText('Display preferences unavailable'),
                            TextButton(
                              onPressed: () => ref.invalidate(
                                mobileTerminalDisplayControllerProvider,
                              ),
                              child: const MobileText('Retry'),
                            ),
                          ],
                        )
                      : const CircularProgressIndicator(),
                )
              : Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Expanded(
                      child: ListView(
                        padding: const EdgeInsets.all(16),
                        children: [
                          const MobileText(
                            'On this phone · applies to all terminals',
                          ),
                          const SizedBox(height: 12),
                          Container(
                            key: const ValueKey('terminal-display-preview'),
                            padding: EdgeInsets.all(
                              prefs.compactPadding ? 4 : 12,
                            ),
                            decoration: BoxDecoration(
                              color: AleraTokens.background,
                              borderRadius: BorderRadius.circular(8),
                            ),
                            child: Text(
                              '> git status\nOn branch main\n  modified: src/main.rs\n中文 / emoji ✓',
                              style: TextStyle(
                                fontFamily: AleraTokens.monoFontFamily,
                                fontSize: prefs.fontSize,
                                height: prefs.lineHeight,
                              ),
                            ),
                          ),
                          const SizedBox(height: 20),
                          Text(
                            mobileText(context, 'Font size · {size}', {
                              'size': prefs.fontSize.toStringAsFixed(0),
                            }),
                            style: Theme.of(context).textTheme.titleMedium,
                          ),
                          Row(
                            children: [
                              IconButton(
                                tooltip: mobileText(
                                  context,
                                  'Decrease font size',
                                ),
                                onPressed:
                                    _saving ||
                                        prefs.fontSize <=
                                            MobileTerminalDisplayPrefs
                                                .minFontSize
                                    ? null
                                    : () => setState(
                                        () => _draft = prefs.copyWith(
                                          fontSize: prefs.fontSize - 1,
                                        ),
                                      ),
                                icon: const Icon(Icons.remove),
                              ),
                              Expanded(
                                child: Slider(
                                  key: const ValueKey('terminal-font-size'),
                                  value: prefs.fontSize,
                                  min: MobileTerminalDisplayPrefs.minFontSize,
                                  max: MobileTerminalDisplayPrefs.maxFontSize,
                                  divisions: 13,
                                  label: prefs.fontSize.toStringAsFixed(0),
                                  onChanged: _saving
                                      ? null
                                      : (value) => setState(
                                          () => _draft = prefs.copyWith(
                                            fontSize: value,
                                          ),
                                        ),
                                ),
                              ),
                              IconButton(
                                tooltip: mobileText(
                                  context,
                                  'Increase font size',
                                ),
                                onPressed:
                                    _saving ||
                                        prefs.fontSize >=
                                            MobileTerminalDisplayPrefs
                                                .maxFontSize
                                    ? null
                                    : () => setState(
                                        () => _draft = prefs.copyWith(
                                          fontSize: prefs.fontSize + 1,
                                        ),
                                      ),
                                icon: const Icon(Icons.add),
                              ),
                            ],
                          ),
                          Text(
                            mobileText(context, 'Line spacing · {size}', {
                              'size': prefs.lineHeight.toStringAsFixed(1),
                            }),
                            style: Theme.of(context).textTheme.titleMedium,
                          ),
                          Slider(
                            key: const ValueKey('terminal-line-spacing'),
                            value: prefs.lineHeight,
                            min: MobileTerminalDisplayPrefs.minLineHeight,
                            max: MobileTerminalDisplayPrefs.maxLineHeight,
                            divisions: 6,
                            label: prefs.lineHeight.toStringAsFixed(1),
                            onChanged: _saving
                                ? null
                                : (value) => setState(
                                    () => _draft = prefs.copyWith(
                                      lineHeight: value,
                                    ),
                                  ),
                          ),
                          SwitchListTile(
                            contentPadding: EdgeInsets.zero,
                            title: const MobileText('Compact margins'),
                            subtitle: const MobileText(
                              'Use more of the available width',
                            ),
                            value: prefs.compactPadding,
                            onChanged: _saving
                                ? null
                                : (value) => setState(
                                    () => _draft = prefs.copyWith(
                                      compactPadding: value,
                                    ),
                                  ),
                          ),
                          SwitchListTile(
                            contentPadding: EdgeInsets.zero,
                            title: const MobileText('Blinking cursor'),
                            value: prefs.cursorBlink,
                            onChanged: _saving
                                ? null
                                : (value) => setState(
                                    () => _draft = prefs.copyWith(
                                      cursorBlink: value,
                                    ),
                                  ),
                          ),
                          const SizedBox(height: 12),
                          MobileText(
                            'Applying may resize the current PTY and reflow scrollback. It will not restart the process or change desktop preferences.',
                            style: Theme.of(context).textTheme.bodySmall,
                          ),
                        ],
                      ),
                    ),
                    Padding(
                      padding: const EdgeInsets.fromLTRB(12, 4, 12, 12),
                      child: FilledButton(
                        style: FilledButton.styleFrom(
                          minimumSize: const Size(0, 48),
                        ),
                        onPressed: _saving || prefs == saved
                            ? null
                            : () => _save(prefs),
                        child: MobileText(
                          _saving ? 'Saving…' : 'Apply display settings',
                        ),
                      ),
                    ),
                  ],
                ),
        ),
      ),
    );
  }
}
