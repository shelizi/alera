import 'package:alera/src/features/ai_assist/domain/ai_assist_settings.dart';

import 'package:alera/src/features/editor_assist/application/editor_assist_runner.dart';
import 'package:alera/src/features/management_agent/application/management_editor_context_source.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

/// The prompt box of the editor. It asks and shows the answer. A proposed
/// change is drawn by the editor, which writes nothing until it is accepted.
class EditorAssistBox extends StatefulWidget {
  const EditorAssistBox({
    super.key,
    required this.tabId,
    required this.runner,
    required this.settings,
    required this.source,
    required this.onAcceptAll,
    required this.onDiscardAll,
    required this.onStep,
    required this.onProposal,
    required this.onClose,
    required this.onContinueInChat,
    required this.focusNode,
    this.target,
    this.proposal,
    this.problem,
    this.changes = 0,
    this.change = 0,
  });

  final String tabId;
  final EditorAssistRunner runner;
  final AiAssistSettings settings;
  final DesktopEditorContextSource source;

  /// Of the prompt field. Whoever opens the box asks for the keyboard with it,
  /// which the editor would otherwise keep.
  final FocusNode focusNode;

  /// The change that the editor shows.
  final EditorEditTarget? target;
  final ManagementEditProposal? proposal;

  /// Why [proposal] cannot be applied, or null when it can.
  final String? problem;

  /// How many changes wait in the code, and the one the shortcuts act on.
  final int changes;
  final int change;
  final VoidCallback onAcceptAll;
  final VoidCallback onDiscardAll;
  final ValueChanged<int> onStep;
  final void Function(EditorEditTarget target, ManagementEditProposal? proposal)
  onProposal;
  final VoidCallback onClose;
  final void Function(String sessionId) onContinueInChat;

  @override
  State<EditorAssistBox> createState() => _EditorAssistBoxState();
}

/// Earlier requests, recalled with the Up key.
final _asked = <String>[];

class _EditorAssistBoxState extends State<EditorAssistBox> {
  final _words = TextEditingController();
  String? _model;
  String? _seenProposal;
  int _recall = 0;

  @override
  void initState() {
    super.initState();
    widget.runner.addListener(_runnerChanged);
    _words.text = widget.runner.drafts[widget.tabId] ?? '';
    _words.addListener(_keepDraft);
    // A change opened from the chat is not replaced by the last reply.
    if (widget.proposal != null) _seenProposal = widget.runner.proposalId;
    // A box that was closed while the answer came shows its change now.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _runnerChanged();
      // The first answer should not wait for the conversation to open.
      if (mounted && widget.proposal == null) {
        widget.runner.warm(_choice, widget.source.capture()?.text);
      }
    });
  }

  @override
  void dispose() {
    widget.runner.removeListener(_runnerChanged);
    _words.dispose();
    super.dispose();
  }

  void _keepDraft() => widget.runner.drafts[widget.tabId] = _words.text;

  /// The reply of this tab. Another tab of the worktree never shows it.
  String? get _reply =>
      widget.runner.replyTabId == widget.tabId ? widget.runner.reply : null;

  void _runnerChanged() {
    if (!mounted) return;
    setState(() {});
    final runner = widget.runner;
    final id = runner.proposalId;
    if (runner.replyTabId != widget.tabId || id == null) return;
    if (id == _seenProposal || runner.discarded.contains(id)) return;
    _seenProposal = id;
    final target = widget.source.editors.editTargets[id];
    if (target == null || target.tabId != widget.tabId) return;
    widget.onProposal(target, runner.proposal);
  }

  /// The request that the shown change answers, also when it was opened from
  /// the chat.
  String? get _editId => widget.source.editors.editTargets.entries
      .where((entry) => identical(entry.value, widget.target))
      .firstOrNull
      ?.key;

  EditorAssistChoice get _choice {
    final settings = widget.settings;
    const operation = AiAssistOperation.editorAssist;
    final model = _model ?? settings.modelForOperation(operation);
    return (
      provider: settings.agentTypeFor(operation)?.key,
      model: model,
      thinking: settings.thinkingForOperation(operation, model),
      once: _model != null,
    );
  }

  void _submit() {
    final draft = _words.value;
    final words = draft.text.trim();
    // An input method that still composes keeps its Enter.
    if (words.isEmpty || !_words.value.composing.isCollapsed) return;
    _asked
      ..remove(words)
      ..add(words);
    _recall = 0;
    // What the editor shows is fixed now, also for a request that has to wait.
    final context = widget.source.captureContext();
    final target = widget.source.capture();
    final instructions = widget.settings.instructionsFor(
      AiAssistOperation.editorAssist,
    );
    _discard();
    final tabId = widget.tabId;
    widget.runner.ask(
      EditorAssistRequest(
        tabId: tabId,
        words: words,
        choice: _choice,
        compose: (key) => widget.source.composeWith(
          words,
          context,
          target,
          conversation: key,
          assistant: true,
          instructions: instructions,
        ),
        // Without the context of the file there is nothing to change.
        file: context == null ? null : target?.text,
        composeWhole: (key) => widget.source.composeWith(
          words,
          context,
          target,
          conversation: key,
          assistant: true,
          instructions: instructions,
          wholeFile: true,
        ),
        editId: () => widget.source.editors.editTargets.entries
            .where((entry) => identical(entry.value, target))
            .firstOrNull
            ?.key,
        forget: widget.source.forget,
        restoreDraft: () {
          if (mounted && widget.tabId == tabId && _words.text.isEmpty) {
            _words.value = draft;
          }
        },
      ),
    );
    setState(() {
      _words.clear();
      _model = null;
    });
  }

  void _discard() {
    if (widget.proposal != null) widget.onDiscardAll();
  }

  void _accept() {
    if (widget.proposal != null && widget.changes > 0) widget.onAcceptAll();
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent || !_words.value.composing.isCollapsed) {
      return KeyEventResult.ignored;
    }
    switch (event.logicalKey) {
      case LogicalKeyboardKey.escape:
        if (widget.proposal != null) {
          _discard();
        } else {
          widget.onClose();
        }
      case LogicalKeyboardKey.enter
          when _words.text.isEmpty && widget.proposal != null:
        _accept();
      case LogicalKeyboardKey.enter
          when !HardwareKeyboard.instance.isShiftPressed:
        _submit();
      case LogicalKeyboardKey.arrowUp
          when (_words.text.isEmpty || _recall > 0) && _recall < _asked.length:
        _recall++;
        _words.text = _asked[_asked.length - _recall];
      default:
        return KeyEventResult.ignored;
    }
    return KeyEventResult.handled;
  }

  /// What the box is doing, in one glance.
  (String, IconData, Color) _state(ColorScheme colors) {
    final runner = widget.runner;
    if (runner.busy) return ('Working', Icons.autorenew, colors.primary);
    if (runner.error != null) {
      return ('Failed', Icons.error_outline, colors.error);
    }
    if (widget.proposal != null) {
      return ('Review Changes', Icons.difference_outlined, colors.primary);
    }
    if (runner.waiting.isNotEmpty) {
      return ('Queued', Icons.schedule, colors.onSurfaceVariant);
    }
    return _reply != null
        ? ('Done', Icons.check_circle_outline, colors.primary)
        : ('Editor Assistant', Icons.auto_awesome, colors.onSurfaceVariant);
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final runner = widget.runner;
    final attached = widget.source.attached;
    final answer = _reply;
    // What the conversation uses wins over what was asked for.
    final model = _model ?? runner.model ?? _choice.model;
    String text(String source, [Map<String, String>? values]) =>
        managementText(context, source, values ?? const {});
    Widget note(String value, [Color? color]) => Padding(
      padding: const EdgeInsets.only(top: 6),
      child: Text(
        value,
        style: theme.textTheme.bodySmall?.copyWith(color: color),
      ),
    );
    Widget action(String label, VoidCallback onPressed) =>
        TextButton(onPressed: onPressed, child: Text(text(label)));
    Widget small(String tooltip, IconData icon, VoidCallback onPressed) =>
        IconButton(
          tooltip: text(tooltip),
          iconSize: 14,
          visualDensity: VisualDensity.compact,
          onPressed: onPressed,
          icon: Icon(icon),
        );
    final proposal = widget.proposal;
    final (state, icon, color) = _state(colors);
    final modelLabel = model == null
        ? null
        : ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 140),
            child: Text(
              model,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.labelSmall,
            ),
          );
    return Material(
      elevation: 8,
      borderRadius: BorderRadius.circular(10),
      color: colors.surfaceContainerHigh,
      child: Padding(
        padding: const EdgeInsets.all(10),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                Icon(icon, size: 16, color: color),
                const SizedBox(width: 6),
                Expanded(
                  child: Text(
                    text(state),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.labelMedium?.copyWith(color: color),
                  ),
                ),
                if (runner.models.isNotEmpty)
                  PopupMenuButton<String>(
                    tooltip: text('Model for This Time'),
                    onSelected: (value) => setState(() => _model = value),
                    itemBuilder: (_) => [
                      for (final one in runner.models)
                        PopupMenuItem(
                          value: one.value,
                          child: Text(
                            one.free
                                ? '${one.name} · ${text('Free')}'
                                : one.name,
                          ),
                        ),
                    ],
                    child: modelLabel,
                  )
                else
                  ?modelLabel,
                small('Close', Icons.close, widget.onClose),
              ],
            ),
            if (runner.busy) const LinearProgressIndicator(),
            // What can grow scrolls, so the buttons stay in reach.
            Flexible(
              child: SingleChildScrollView(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (attached != null)
                      ManagementEditorContextCard(
                        attached,
                        onRemove: widget.source.dismiss,
                        onAttachSecret:
                            attached.secret && attached.selection.isEmpty
                            ? () => setState(widget.source.attachSecret)
                            : null,
                      ),
                    Focus(
                      onKeyEvent: _key,
                      child: TextField(
                        controller: _words,
                        focusNode: widget.focusNode,
                        minLines: 1,
                        maxLines: 5,
                        style: theme.textTheme.bodyMedium,
                        decoration: InputDecoration(
                          hintText: text(
                            'Ask about this file or describe a change',
                          ),
                        ),
                      ),
                    ),
                    if (runner.waiting.isNotEmpty)
                      note(text('Waiting for the Current Request')),
                    for (final (index, request) in runner.waiting.indexed)
                      Row(
                        children: [
                          Expanded(
                            child: Text(
                              request.words,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: theme.textTheme.bodySmall,
                            ),
                          ),
                          small(
                            'Cancel',
                            Icons.close,
                            () => runner.cancelWaiting(index),
                          ),
                        ],
                      ),
                    if (runner.error case final error?)
                      Padding(
                        padding: const EdgeInsets.only(top: 6),
                        child: ManagementHostError(
                          error,
                          key: ValueKey(error),
                          style: theme.textTheme.bodySmall?.copyWith(
                            color: colors.error,
                          ),
                        ),
                      ),
                    if (runner.missingModel case final missing?)
                      note(
                        text(
                          'The model {model} is not offered here, so {actual} '
                          'is used.',
                          {'model': missing, 'actual': runner.model ?? ''},
                        ),
                      ),
                    if (answer != null && answer.isNotEmpty)
                      Padding(
                        padding: const EdgeInsets.only(top: 6),
                        child: SelectableText(
                          answer,
                          style: theme.textTheme.bodySmall,
                        ),
                      ),
                    if (proposal != null)
                      if (widget.problem case final reason?)
                        note(text(reason), colors.error),
                  ],
                ),
              ),
            ),
            if (proposal != null && widget.changes > 1)
              Row(
                children: [
                  small(
                    'Previous Change',
                    Icons.keyboard_arrow_up,
                    () => widget.onStep(-1),
                  ),
                  Text(
                    text('{index} of {count}', {
                      'index': '${widget.change + 1}',
                      'count': '${widget.changes}',
                    }),
                    style: theme.textTheme.labelSmall,
                  ),
                  small(
                    'Next Change',
                    Icons.keyboard_arrow_down,
                    () => widget.onStep(1),
                  ),
                ],
              ),
            Wrap(
              spacing: 4,
              runSpacing: 4,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                if (proposal != null) ...[
                  if (widget.changes > 0)
                    FilledButton(
                      onPressed: widget.problem == null ? _accept : null,
                      child: Text(
                        text(widget.changes > 1 ? 'Accept All' : 'Accept'),
                      ),
                    ),
                  if (widget.problem != null)
                    action(
                      'Copy',
                      () => Clipboard.setData(
                        ClipboardData(text: proposal.copyText),
                      ),
                    ),
                  action(widget.changes > 1 ? 'Discard All' : 'Discard', () {
                    _discard();
                    // The click took the keyboard from the box.
                    widget.focusNode.requestFocus();
                  }),
                ],
                if (runner.busy) action('Cancel', runner.cancelCurrent),
                if (runner.sessionId case final id? when !runner.busy)
                  action('Continue in Chat', () async {
                    final source = widget.source;
                    final editId = _editId;
                    final open = widget.onContinueInChat;
                    if (!await runner.releaseToChat()) return;
                    source.want(id, editId);
                    open(id);
                  }),
                action('Clear and Start Over', () {
                  _discard();
                  runner.startOver();
                  widget.focusNode.requestFocus();
                }),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
