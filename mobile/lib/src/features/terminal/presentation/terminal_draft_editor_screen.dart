import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_controller.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_settings_controller.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_state.dart';
import 'package:alera_mobile/src/features/ai_dictation/presentation/mobile_ai_dictation_control.dart';
import 'package:alera_mobile/src/features/ai_dictation/presentation/mobile_ai_dictation_review_bar.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_compose_draft.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_compose_history_screen.dart';
import 'package:alera_mobile/src/features/workbench/presentation/prompt_path_insertion.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// Live edit of the same tab's draft. Done/back returns to the terminal;
/// sending remains on the terminal, where the current output is visible.
class TerminalDraftEditorScreen extends ConsumerStatefulWidget {
  const TerminalDraftEditorScreen({
    super.key,
    required this.hostId,
    required this.tabId,
    required this.draft,
    this.onPickAttachments,
  });
  final String hostId;
  final String tabId;
  final TerminalComposeDraft draft;
  final Future<List<String>> Function()? onPickAttachments;

  @override
  ConsumerState<TerminalDraftEditorScreen> createState() =>
      _TerminalDraftEditorScreenState();
}

class _TerminalDraftEditorScreenState
    extends ConsumerState<TerminalDraftEditorScreen> {
  late final _controller = TextEditingController.fromValue(widget.draft.value);
  bool _syncing = false;
  bool _attaching = false;
  bool _choosingHistory = false;
  String get _targetKey => 'terminal-${widget.tabId}-expanded';

  @override
  void initState() {
    super.initState();
    _controller.addListener(_textChanged);
    widget.draft.addListener(_draftChanged);
  }

  void _textChanged() {
    if (!_syncing) widget.draft.update(_controller.value);
  }

  void _draftChanged() {
    if (!mounted) return;
    final value = widget.draft.value;
    if (_controller.text != value.text ||
        _controller.selection != value.selection) {
      _syncing = true;
      _controller.value = value;
      _syncing = false;
    }
    setState(() {});
  }

  @override
  void dispose() {
    widget.draft.removeListener(_draftChanged);
    _controller.dispose();
    super.dispose();
  }

  Future<void> _attach() async {
    final pick = widget.onPickAttachments;
    if (pick == null || _attaching || widget.draft.sending) return;
    setState(() => _attaching = true);
    try {
      final paths = await pick();
      if (mounted && paths.isNotEmpty) insertPromptPaths(_controller, paths);
    } on Object {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(content: MobileText('Attachment could not be added')),
        );
      }
    } finally {
      if (mounted) setState(() => _attaching = false);
    }
  }

  Future<void> _history() async {
    if (_choosingHistory || _attaching || widget.draft.sending) return;
    setState(() => _choosingHistory = true);
    FocusManager.instance.primaryFocus?.unfocus();
    try {
      final entry = await Navigator.of(context).push<String>(
        MaterialPageRoute(
          builder: (_) => TerminalComposeHistoryScreen(draft: widget.draft),
        ),
      );
      if (!mounted || entry == null || widget.draft.sending) return;
      final value = _controller.value;
      if (value.text == entry) return;
      var replace = true;
      if (value.text.isNotEmpty) {
        final action = await showDialog<bool>(
          context: context,
          builder: (context) => AlertDialog(
            title: const MobileText('Use sent input'),
            content: const MobileText(
              'Your current draft is not empty. Replace it or insert the history at the cursor? Nothing will be sent.',
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context),
                child: const MobileText('Cancel'),
              ),
              TextButton(
                onPressed: () => Navigator.pop(context, false),
                child: const MobileText('Insert'),
              ),
              FilledButton(
                onPressed: () => Navigator.pop(context, true),
                child: const MobileText('Replace'),
              ),
            ],
          ),
        );
        if (!mounted ||
            action == null ||
            widget.draft.sending ||
            _controller.value != value) {
          return;
        }
        replace = action;
      }
      final selection = value.selection;
      final start = selection.isValid
          ? selection.start.clamp(0, value.text.length)
          : value.text.length;
      final end = selection.isValid
          ? selection.end.clamp(0, value.text.length)
          : value.text.length;
      final text = replace ? entry : value.text.replaceRange(start, end, entry);
      _controller.value = TextEditingValue(
        text: text,
        selection: TextSelection.collapsed(
          offset: replace ? text.length : start + entry.length,
        ),
      );
    } finally {
      if (mounted) setState(() => _choosingHistory = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final dictationEnabled =
        ref.watch(mobileAiDictationSettingsControllerProvider).value?.enabled ==
        true;
    final dictation = ref.watch(
      mobileAiDictationControllerProvider(widget.hostId, _targetKey),
    );
    final voiceBusy = dictation.stage != MobileAiDictationStage.idle;
    final busy =
        voiceBusy || _attaching || _choosingHistory || widget.draft.sending;
    return PopScope(
      canPop: !busy,
      child: Scaffold(
        appBar: AppBar(title: const MobileText('Edit terminal draft')),
        body: SafeArea(
          child: Padding(
            padding: const EdgeInsets.fromLTRB(12, 8, 12, 8),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                MobileText(
                  'Changes stay in this tab. Return to the terminal to send.',
                  style: Theme.of(context).textTheme.bodySmall,
                ),
                const SizedBox(height: 6),
                Expanded(
                  child: TextField(
                    key: const ValueKey('expanded-terminal-draft'),
                    controller: _controller,
                    readOnly: widget.draft.sending,
                    autofocus: true,
                    expands: true,
                    maxLines: null,
                    minLines: null,
                    textAlignVertical: TextAlignVertical.top,
                    autocorrect: true,
                    enableSuggestions: true,
                    textInputAction: TextInputAction.newline,
                    style: const TextStyle(fontFamily: 'monospace'),
                    decoration: InputDecoration(
                      hintText: mobileText(
                        context,
                        'Type a long command or prompt',
                      ),
                      alignLabelWithHint: true,
                    ),
                  ),
                ),
                MobileAiDictationReviewBar(
                  hostId: widget.hostId,
                  targetKey: _targetKey,
                ),
                Padding(
                  padding: const EdgeInsets.only(top: 6),
                  child: Wrap(
                    alignment: WrapAlignment.spaceBetween,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    children: [
                      IconButton(
                        tooltip: mobileText(context, 'Sent history'),
                        icon: const Icon(Icons.history),
                        onPressed: busy ? null : _history,
                        constraints: const BoxConstraints(
                          minWidth: 48,
                          minHeight: 48,
                        ),
                      ),
                      if (widget.onPickAttachments != null)
                        IconButton(
                          tooltip: mobileText(context, 'Add Attachment'),
                          icon: _attaching
                              ? const SizedBox.square(
                                  dimension: 20,
                                  child: CircularProgressIndicator(
                                    strokeWidth: 2,
                                  ),
                                )
                              : const Icon(Icons.attach_file),
                          onPressed: busy ? null : _attach,
                          constraints: const BoxConstraints(
                            minWidth: 48,
                            minHeight: 48,
                          ),
                        ),
                      if (dictationEnabled)
                        SizedBox.square(
                          dimension: 48,
                          child: MobileAiDictationControl(
                            hostId: widget.hostId,
                            targetKey: _targetKey,
                            tabId: widget.tabId,
                            controller: _controller,
                            enabled:
                                !_attaching &&
                                !_choosingHistory &&
                                !widget.draft.sending,
                          ),
                        ),
                      Text(
                        mobileText(context, '{count} chars', {
                          'count': _controller.text.length,
                        }),
                        style: Theme.of(context).textTheme.labelSmall,
                      ),
                      FilledButton(
                        onPressed: busy
                            ? null
                            : () => Navigator.of(context).pop(),
                        style: FilledButton.styleFrom(
                          minimumSize: const Size(80, 48),
                        ),
                        child: const MobileText('Done'),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
