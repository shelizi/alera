import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:async';

import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/terminal/domain/terminal_compose_draft.dart';
import 'package:alera_mobile/src/features/terminal/presentation/terminal_draft_editor_screen.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_controller.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_state.dart';
import 'package:alera_mobile/src/features/ai_dictation/application/mobile_ai_dictation_settings_controller.dart';
import 'package:alera_mobile/src/features/ai_dictation/presentation/mobile_ai_dictation_control.dart';
import 'package:alera_mobile/src/features/ai_dictation/presentation/mobile_ai_dictation_review_bar.dart';
import 'package:alera_mobile/src/features/workbench/presentation/prompt_path_insertion.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:logging/logging.dart';

/// Compose-mode input: type the full text, then send it. Send submits with
/// Enter; long-press Send offers sending without it.
///
/// Every trailing control is a full tap target at the shared inset, so Send
/// lines up with the mode toggle on the quick-key bar above.
class const TerminalComposeBar({
  super.key,
  required final String hostId,
  required final String tabId,
  required this.onSend,
  this.onPickAttachments,
  final TextEditingValue? initialDraft,
  final ValueChanged<TextEditingValue>? onDraftChanged,
  final TerminalComposeDraft? draftModel,
  final bool canSend = true,
  final Widget Function(VoidCallback? expand)? accessoryBuilder,
}) extends ConsumerStatefulWidget {
  /// Called with the composed text. How the text and the Enter reach the PTY is
  /// the controller's decision, not this bar's; see
  /// `terminal_compose_delivery.dart`.
  final FutureOr<void> Function(String text, {required bool withEnter}) onSend;

  /// Resolves with the host paths to insert, or an empty list when the user
  /// backs out. Null hides the attach control, which is what an older host
  /// without any upload capability gets.
  final Future<List<String>> Function()? onPickAttachments;

  @override
  ConsumerState<TerminalComposeBar> createState() => _TerminalComposeBarState();
}

class _TerminalComposeBarState extends ConsumerState<TerminalComposeBar> {
  late final TerminalComposeDraft _draft =
      widget.draftModel ?? TerminalComposeDraft(widget.initialDraft);
  late final TextEditingController _controller =
      TextEditingController.fromValue(_draft.value);
  bool _syncing = false;
  bool _attaching = false;
  bool _confirming = false;
  bool _expanded = false;

  Future<void> _openExpanded() async {
    if (_expanded ||
        _attaching ||
        _confirming ||
        _draft.sending ||
        ref
                .read(
                  mobileAiDictationControllerProvider(
                    widget.hostId,
                    'terminal-${widget.tabId}',
                  ),
                )
                .stage !=
            MobileAiDictationStage.idle) {
      return;
    }
    final hostId = widget.hostId;
    final tabId = widget.tabId;
    final pick = widget.onPickAttachments;
    setState(() => _expanded = true);
    FocusManager.instance.primaryFocus?.unfocus();
    try {
      await Navigator.of(context).push<void>(
        MaterialPageRoute(
          builder: (_) => TerminalDraftEditorScreen(
            hostId: hostId,
            tabId: tabId,
            draft: _draft,
            onPickAttachments: pick == null
                ? null
                : () async {
                    if (!mounted ||
                        !_expanded ||
                        widget.hostId != hostId ||
                        widget.tabId != tabId) {
                      return const <String>[];
                    }
                    return pick();
                  },
          ),
        ),
      );
    } finally {
      if (mounted) setState(() => _expanded = false);
    }
  }

  bool get _hasText => _controller.text.isNotEmpty;
  bool get _canSend =>
      widget.canSend &&
      !_draft.sending &&
      !_attaching &&
      !_confirming &&
      !_expanded;

  @override
  void initState() {
    super.initState();
    _draft.addListener(_draftChanged);
    _controller.addListener(_textChanged);
  }

  void _textChanged() {
    if (_syncing) return;
    _draft.update(_controller.value);
  }

  void _draftChanged() {
    if (!mounted) return;
    final next = _draft.value;
    if (_controller.text != next.text ||
        _controller.selection != next.selection) {
      _syncing = true;
      _controller.value = next;
      _syncing = false;
    }
    widget.onDraftChanged?.call(next);
    setState(() {});
  }

  @override
  void dispose() {
    _draft.removeListener(_draftChanged);
    _controller.dispose();
    super.dispose();
  }

  Future<void> _send({required bool withEnter}) async {
    if (!_canSend || (!_hasText && !withEnter)) return;
    if (_draft.unconfirmed) {
      final observedText = _controller.text;
      setState(() => _confirming = true);
      bool? confirmed;
      try {
        confirmed = await showDialog<bool>(
          context: context,
          builder: (dialogContext) => AlertDialog(
            title: const MobileText('Previous send not confirmed'),
            content: const MobileText(
              'The previous input may already have reached the terminal. Check the output before sending again.',
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(dialogContext, false),
                child: const MobileText('Cancel'),
              ),
              FilledButton(
                onPressed: () => Navigator.pop(dialogContext, true),
                child: const MobileText('Send again'),
              ),
            ],
          ),
        );
      } finally {
        if (mounted) setState(() => _confirming = false);
      }
      if (!mounted ||
          confirmed != true ||
          !_canSend ||
          _controller.text != observedText ||
          ModalRoute.of(context)?.isCurrent != true) {
        return;
      }
    }
    await _draft.send(widget.onSend, withEnter: withEnter);
  }

  Future<void> _sendOptions() async {
    if (!_canSend) return;
    final withEnter = await showModalBottomSheet<bool>(
      context: context,
      builder: (context) => SafeArea(
        child: Column(
          mainAxisSize: .min,
          children: <Widget>[
            ListTile(
              leading: const Icon(Icons.keyboard_return),
              title: const MobileText('Send With Enter'),
              onTap: () => Navigator.of(context).pop(true),
            ),
            ListTile(
              leading: const Icon(Icons.text_fields),
              title: const MobileText('Send Without Enter'),
              onTap: () => Navigator.of(context).pop(false),
            ),
          ],
        ),
      ),
    );
    if (mounted && withEnter != null) await _send(withEnter: withEnter);
  }

  Future<void> _attach() async {
    final pick = widget.onPickAttachments;
    if (pick == null || _attaching || _draft.sending || _expanded) {
      return;
    }
    setState(() => _attaching = true);
    try {
      final paths = await pick();
      if (paths.isEmpty) {
        return;
      }
      if (!mounted) {
        // The upload already reached the runtime, so losing it here is worth a
        // record rather than the silence this used to fail with.
        Logger('TerminalComposeBar').warning(
          'discarded ${paths.length} attachment path(s) after the composer '
          'was rebuilt',
        );
        return;
      }
      insertPromptPaths(_controller, paths);
    } finally {
      if (mounted) {
        setState(() => _attaching = false);
      }
    }
  }

  Widget _action(Widget child) {
    return SizedBox.square(dimension: AleraTokens.minTapTarget, child: child);
  }

  @override
  Widget build(BuildContext context) {
    final dictationEnabled =
        ref.watch(mobileAiDictationSettingsControllerProvider).value?.enabled ==
        true;
    final voiceIdle = ref.watch(
      mobileAiDictationControllerProvider(
        widget.hostId,
        'terminal-${widget.tabId}',
      ).select((state) => state.stage == MobileAiDictationStage.idle),
    );
    final canExpand =
        voiceIdle &&
        !_expanded &&
        !_draft.sending &&
        !_attaching &&
        !_confirming;
    final trailing = <Widget>[
      _action(
        GestureDetector(
          onLongPress: _hasText && _canSend ? _sendOptions : null,
          child: IconButton.filled(
            tooltip: mobileText(context, _draft.sending ? 'Sending' : 'Send'),
            onPressed: _canSend ? () => _send(withEnter: true) : null,
            // Fills the whole tap target so the circle is exactly as tall as
            // the field beside it, instead of a 40dp glyph floating in 48dp.
            style: IconButton.styleFrom(
              minimumSize: const .square(AleraTokens.minTapTarget),
              padding: EdgeInsets.zero,
            ),
            icon: _draft.sending
                ? const SizedBox.square(
                    dimension: 20,
                    child: CircularProgressIndicator(strokeWidth: 2),
                  )
                : const Icon(Icons.arrow_upward),
          ),
        ),
      ),
    ];
    final composer = ColoredBox(
      color: AleraTokens.surface,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(
          AleraTokens.terminalInputInset,
          AleraTokens.spaceXs,
          AleraTokens.terminalInputInset,
          AleraTokens.spaceSm,
        ),
        child: Column(
          mainAxisSize: .min,
          children: <Widget>[
            MobileAiDictationReviewBar(
              hostId: widget.hostId,
              targetKey: 'terminal-${widget.tabId}',
            ),
            if (_draft.unconfirmed)
              Padding(
                padding: const EdgeInsets.only(bottom: 4),
                child: MobileText(
                  'Send not confirmed · review terminal',
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
              ),
            Row(
              crossAxisAlignment: .end,
              children: <Widget>[
                Expanded(
                  // The field's own chrome is drawn here rather than through
                  // InputDecoration: the decorator paints at its intrinsic height
                  // and aligns to the top, so a minHeight constraint stretched the
                  // hit box while still painting a 21dp sliver next to a 48dp Send.
                  child: Container(
                    key: const ValueKey<String>('terminal-compose-field'),
                    constraints: const BoxConstraints(
                      minHeight: AleraTokens.minTapTarget,
                    ),
                    padding: EdgeInsets.only(
                      // An in-field control supplies the inset on its own side, so
                      // it hugs the field edge instead of floating inside it.
                      left: widget.onPickAttachments == null
                          ? AleraTokens.spaceMd
                          : AleraTokens.spaceXs,
                      right: dictationEnabled ? 0 : AleraTokens.spaceMd,
                    ),
                    decoration: BoxDecoration(
                      color: AleraTokens.surfaceElevated,
                      borderRadius: BorderRadius.circular(AleraTokens.radiusSm),
                      border: Border.all(color: AleraTokens.borderSubtle),
                    ),
                    child: Row(
                      // Pinned to the first line: a growing field pushes text down,
                      // not the controls.
                      crossAxisAlignment: .start,
                      children: <Widget>[
                        if (widget.onPickAttachments != null)
                          SizedBox(
                            // Narrower than a full tap target so it costs the text
                            // as little width as possible, but still the full
                            // height, which is where the thumb actually lands.
                            width: AleraTokens.space32,
                            height: AleraTokens.minTapTarget,
                            child: IconButton(
                              tooltip: mobileText(context, 'Add Attachment'),
                              padding: EdgeInsets.zero,
                              constraints: const BoxConstraints(
                                minWidth: AleraTokens.space32,
                                minHeight: AleraTokens.minTapTarget,
                              ),
                              onPressed:
                                  _attaching || _draft.sending || _expanded
                                  ? null
                                  : _attach,
                              icon: _attaching
                                  ? const SizedBox.square(
                                      dimension: AleraTokens.spaceLg,
                                      child: CircularProgressIndicator(
                                        strokeWidth: AleraTokens.strokeSm,
                                      ),
                                    )
                                  : const Icon(
                                      Icons.add,
                                      size: AleraTokens.space20,
                                    ),
                            ),
                          ),
                        Expanded(
                          // One line centres against the buttons; more lines grow
                          // downward while the buttons stay on the first line.
                          child: Container(
                            constraints: const BoxConstraints(
                              minHeight: AleraTokens.minTapTarget,
                            ),
                            alignment: Alignment.centerLeft,
                            child: TextField(
                              controller: _controller,
                              readOnly: _draft.sending || _expanded,
                              minLines: 1,
                              maxLines: AleraTokens.composeBarMaxLines,
                              autocorrect: true,
                              enableSuggestions: true,
                              textInputAction: .newline,
                              style: const TextStyle(
                                fontFamily: AleraTokens.monoFontFamily,
                              ),
                              // Every border and the fill are cleared, not just `border`:
                              // the app's inputDecorationTheme sets `filled` and its own
                              // enabled/focused borders, which would paint a second boxed
                              // card inside the one above.
                              decoration: InputDecoration(
                                hintText: mobileText(context, 'Type a command'),
                                filled: false,
                                isCollapsed: true,
                                contentPadding: EdgeInsets.zero,
                                border: .none,
                                enabledBorder: .none,
                                focusedBorder: .none,
                                disabledBorder: .none,
                                errorBorder: .none,
                                focusedErrorBorder: .none,
                              ),
                            ),
                          ),
                        ),
                        // Keep the microphone mounted while editing, including
                        // when a recording or an existing draft contains text.
                        if (dictationEnabled)
                          SizedBox.square(
                            dimension: AleraTokens.minTapTarget,
                            child: MobileAiDictationControl(
                              hostId: widget.hostId,
                              targetKey: 'terminal-${widget.tabId}',
                              tabId: widget.tabId,
                              controller: _controller,
                              enabled: !_draft.sending && !_expanded,
                            ),
                          ),
                      ],
                    ),
                  ),
                ),
                for (final action in trailing) ...<Widget>[
                  const SizedBox(width: AleraTokens.terminalInputInset),
                  action,
                ],
              ],
            ),
          ],
        ),
      ),
    );
    final accessoryBuilder = widget.accessoryBuilder;
    return accessoryBuilder == null
        ? composer
        : Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              accessoryBuilder(
                canExpand ? () => unawaited(_openExpanded()) : null,
              ),
              composer,
            ],
          );
  }
}
