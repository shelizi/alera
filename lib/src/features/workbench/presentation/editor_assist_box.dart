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
    required this.applicable,
    required this.apply,
    required this.onProposal,
    required this.onClose,
    required this.onOpenChat,
    required this.focusNode,
    this.target,
    this.proposal,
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
  final String? proposal;

  /// Why [proposal] cannot be applied, or null when it can.
  final String? applicable;
  final bool Function(EditorEditTarget target, String proposal) apply;
  final void Function(EditorEditTarget target, String? proposal) onProposal;
  final VoidCallback onClose;
  final void Function(String sessionId) onOpenChat;

  @override
  State<EditorAssistBox> createState() => _EditorAssistBoxState();
}

/// Earlier requests, recalled with the Up key.
final _asked = <String>[];

class _EditorAssistBoxState extends State<EditorAssistBox> {
  final _words = TextEditingController();
  String? _model;
  String? _seenReply;
  int _recall = 0;

  @override
  void initState() {
    super.initState();
    widget.runner.addListener(_runnerChanged);
    // A change opened from the chat is not replaced by the last reply.
    if (widget.proposal != null) _seenReply = _reply;
    // A box that was closed while the answer came shows its change now.
    WidgetsBinding.instance.addPostFrameCallback((_) => _runnerChanged());
  }

  @override
  void dispose() {
    widget.runner.removeListener(_runnerChanged);
    _words.dispose();
    super.dispose();
  }

  /// The reply of this tab. Another tab of the worktree never shows it.
  String? get _reply =>
      widget.runner.replyTabId == widget.tabId ? widget.runner.reply : null;

  void _runnerChanged() {
    if (!mounted) return;
    setState(() {});
    final reply = _reply;
    if (reply == null || reply == _seenReply) return;
    _seenReply = reply;
    final parsed = managementEditReply(reply);
    final id = parsed.editId;
    if (id == null || widget.runner.discarded.contains(id)) return;
    final target = widget.source.editors.editTargets[id];
    if (target == null || target.tabId != widget.tabId) return;
    widget.onProposal(target, parsed.proposal);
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
          instructions: instructions,
        ),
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
    final target = widget.target;
    if (target == null || widget.proposal == null) return;
    if (_editId case final id?) widget.runner.discarded.add(id);
    widget.onProposal(target, null);
  }

  void _accept() {
    final (target, proposal) = (widget.target, widget.proposal);
    if (target == null || proposal == null || widget.applicable != null) return;
    if (widget.apply(target, proposal)) {
      if (_editId case final id?) widget.runner.discarded.add(id);
      widget.onClose();
    }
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

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final runner = widget.runner;
    final attached = widget.source.attached;
    final answer = switch (_reply) {
      final reply? => managementEditReply(reply).answer,
      null => null,
    };
    // What the conversation uses wins over what was asked for.
    final model = _model ?? runner.model ?? _choice.model;
    String text(String source, [Map<String, String>? values]) =>
        managementText(context, source, values ?? const {});
    Widget note(String value) => Padding(
      padding: const EdgeInsets.only(top: 6),
      child: Text(value, style: theme.textTheme.bodySmall),
    );
    Widget action(String label, VoidCallback onPressed) =>
        TextButton(onPressed: onPressed, child: Text(text(label)));
    final proposal = widget.proposal;
    return Material(
      elevation: 8,
      borderRadius: BorderRadius.circular(10),
      color: theme.colorScheme.surfaceContainerHigh,
      child: Padding(
        padding: const EdgeInsets.all(10),
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (attached != null)
                ManagementEditorContextCard(
                  attached,
                  onRemove: widget.source.dismiss,
                  onAttachSecret: attached.secret && attached.selection.isEmpty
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
                    hintText: text('Ask about this file or describe a change'),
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
                    IconButton(
                      tooltip: text('Cancel'),
                      iconSize: 14,
                      visualDensity: VisualDensity.compact,
                      onPressed: () => runner.cancelWaiting(index),
                      icon: const Icon(Icons.close),
                    ),
                  ],
                ),
              if (runner.busy) ...[
                const SizedBox(height: 6),
                const LinearProgressIndicator(),
              ],
              if (runner.needsApproval)
                note(
                  text('The Agent asks for approval. Answer it in the chat.'),
                ),
              if (runner.error case final error?) note(text(error)),
              if (runner.missingModel case final missing?)
                note(
                  text(
                    'The model {model} is not offered here, so {actual} is used.',
                    {'model': missing, 'actual': runner.model ?? ''},
                  ),
                ),
              if (answer != null && answer.isNotEmpty)
                Padding(
                  padding: const EdgeInsets.only(top: 6),
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(maxHeight: 200),
                    child: SingleChildScrollView(
                      child: SelectableText(
                        answer,
                        style: theme.textTheme.bodySmall,
                      ),
                    ),
                  ),
                ),
              if (proposal != null)
                if (widget.applicable case final reason?) note(text(reason)),
              Wrap(
                spacing: 4,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  if (runner.models.isNotEmpty)
                    PopupMenuButton<String>(
                      tooltip: text('Model for This Time'),
                      onSelected: (value) => setState(() => _model = value),
                      itemBuilder: (_) => [
                        for (final one in runner.models)
                          PopupMenuItem(
                            value: one.value,
                            child: Text(one.name),
                          ),
                      ],
                      child: Text(
                        model ?? '',
                        style: theme.textTheme.labelSmall,
                      ),
                    )
                  else if (model != null)
                    Text(model, style: theme.textTheme.labelSmall),
                  if (proposal != null) ...[
                    if (widget.applicable == null)
                      action('Accept', _accept)
                    else
                      action(
                        'Copy',
                        () => Clipboard.setData(ClipboardData(text: proposal)),
                      ),
                    action('Discard', () {
                      _discard();
                      // The click took the keyboard from the box.
                      widget.focusNode.requestFocus();
                    }),
                  ],
                  if (runner.busy) action('Cancel', runner.cancelCurrent),
                  if (runner.sessionId case final id?)
                    action('Open in Chat', () {
                      widget.source.want(id, _editId);
                      widget.onOpenChat(id);
                    }),
                  action('Clear and Start Over', () {
                    _discard();
                    runner.startOver();
                    widget.focusNode.requestFocus();
                  }),
                  action('Close', widget.onClose),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}
