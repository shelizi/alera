import 'package:alera/src/features/ai_assist/domain/ai_assist_settings.dart';
import 'package:alera/src/features/editor_assist/application/editor_assist_runner.dart';
import 'package:alera/src/features/management_agent/application/management_agent_client.dart';
import 'package:alera/src/features/management_agent/application/management_editor_context_source.dart';
import 'package:alera/src/features/workbench/application/workspace_file_service.dart';
import 'package:alera_management_ui/alera_management_ui.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

/// The prompt box of the editor. It asks, shows the answer and the change that
/// was proposed, and writes nothing until the user accepts.
class EditorAssistBox extends StatefulWidget {
  const EditorAssistBox({
    super.key,
    required this.runner,
    required this.settings,
    required this.source,
    required this.canApply,
    required this.apply,
    required this.onClose,
    required this.onOpenChat,
    this.target,
    this.proposal,
  });

  final EditorAssistRunner runner;
  final AiAssistSettings settings;
  final DesktopEditorContextSource source;

  /// Set when a change asked for in the chat is looked at.
  final EditorEditTarget? target;
  final String? proposal;

  /// False for a file too large to be changed this way.
  final bool canApply;
  final bool Function(EditorEditTarget target, String proposal) apply;
  final VoidCallback onClose;
  final void Function(String sessionId) onOpenChat;

  @override
  State<EditorAssistBox> createState() => _EditorAssistBoxState();
}

/// Earlier requests, recalled with the Up key.
final _asked = <String>[];

class _EditorAssistBoxState extends State<EditorAssistBox> {
  final _words = TextEditingController();
  final _focus = FocusNode();
  String? _model;
  String? _refusal;
  late String? _shownProposal = widget.proposal;
  late EditorEditTarget? _target = widget.target;
  String? _seenReply;
  int _recall = 0;

  @override
  void initState() {
    super.initState();
    _seenReply = widget.runner.reply;
    widget.runner.addListener(_runnerChanged);
  }

  @override
  void didUpdateWidget(EditorAssistBox old) {
    super.didUpdateWidget(old);
    if (widget.proposal != old.proposal || widget.target != old.target) {
      _shownProposal = widget.proposal;
      _target = widget.target;
      _refusal = null;
    }
  }

  @override
  void dispose() {
    widget.runner.removeListener(_runnerChanged);
    _words.dispose();
    _focus.dispose();
    super.dispose();
  }

  void _runnerChanged() {
    if (!mounted) return;
    setState(() {
      final reply = widget.runner.reply;
      if (reply == null || reply == _seenReply) return;
      _seenReply = reply;
      final parsed = managementEditReply(reply);
      final id = parsed.editId;
      _target = id == null ? null : widget.source.targetOf(id);
      _shownProposal = _target == null ? null : parsed.proposal;
      _refusal = null;
    });
  }

  EditorAssistChoice get _choice {
    final settings = widget.settings;
    const operation = AiAssistOperation.editorAssist;
    final model = _model ?? settings.modelForOperation(operation);
    return (
      provider: settings.agentTypeFor(operation)?.key,
      model: model,
      thinking: settings.thinkingForOperation(operation, model),
    );
  }

  void _submit() {
    final words = _words.text.trim();
    // An input method that still composes keeps its Enter.
    if (words.isEmpty || !_words.value.composing.isCollapsed) return;
    _asked
      ..remove(words)
      ..add(words);
    _recall = 0;
    // What the editor shows is fixed now, also for a request that has to wait.
    final attached = widget.source.attached;
    final target = widget.source.capture();
    widget.runner.ask(
      EditorAssistRequest(
        words: words,
        choice: _choice,
        compose: (conversation) => widget.source.composeWith(
          words,
          attached,
          target,
          conversation: conversation,
        ),
        forget: widget.source.forget,
      ),
    );
    setState(() {
      _words.clear();
      _shownProposal = null;
    });
  }

  void _accept() {
    final (target, proposal) = (_target, _shownProposal);
    if (target == null || proposal == null || !widget.canApply) return;
    if (widget.apply(target, proposal)) {
      widget.onClose();
    } else {
      setState(
        () => _refusal = managementText(
          context,
          'The file changed where this belongs, so it was not applied.',
        ),
      );
    }
  }

  KeyEventResult _key(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent || !_words.value.composing.isCollapsed) {
      return KeyEventResult.ignored;
    }
    switch (event.logicalKey) {
      case LogicalKeyboardKey.escape:
        if (_shownProposal != null) {
          setState(() => _shownProposal = null);
        } else {
          widget.onClose();
        }
      case LogicalKeyboardKey.enter
          when _words.text.isEmpty && _shownProposal != null:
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
    final answer = switch (runner.reply) {
      final reply? => managementEditReply(reply).answer,
      null => null,
    };
    final model = _choice.model ?? runner.model;
    Widget note(String text) => Padding(
      padding: const EdgeInsets.only(top: 6),
      child: Text(text, style: theme.textTheme.bodySmall),
    );
    return Material(
      elevation: 8,
      borderRadius: BorderRadius.circular(10),
      color: theme.colorScheme.surfaceContainerHigh,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 460, maxHeight: 480),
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
                    onAttachSecret:
                        attached.secret && attached.selection.isEmpty
                        ? () => setState(widget.source.attachSecret)
                        : null,
                  ),
                Focus(
                  onKeyEvent: _key,
                  child: TextField(
                    controller: _words,
                    focusNode: _focus,
                    autofocus: true,
                    minLines: 1,
                    maxLines: 5,
                    style: theme.textTheme.bodyMedium,
                    decoration: InputDecoration(
                      hintText: managementText(
                        context,
                        'Ask about this file or describe a change',
                      ),
                    ),
                  ),
                ),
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
                        tooltip: managementText(context, 'Cancel'),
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
                    managementText(
                      context,
                      'The Agent asks for approval. Answer it in the chat.',
                    ),
                  ),
                if (runner.error case final error?) note(error),
                if (_refusal case final refusal?) note(refusal),
                if (answer != null && answer.isNotEmpty)
                  Padding(
                    padding: const EdgeInsets.only(top: 6),
                    child: SelectableText(
                      answer,
                      style: theme.textTheme.bodySmall,
                    ),
                  ),
                if (_shownProposal case final proposal?) ...[
                  const SizedBox(height: 6),
                  _Difference(before: _target?.original ?? '', after: proposal),
                  if (!widget.canApply)
                    note(
                      managementText(
                        context,
                        'This file is too large to apply a change to.',
                      ),
                    ),
                ],
                Wrap(
                  spacing: 4,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    if (runner.models.isNotEmpty)
                      PopupMenuButton<String>(
                        tooltip: managementText(context, 'Model for This Time'),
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
                    if (_shownProposal != null && widget.canApply)
                      TextButton(
                        onPressed: _accept,
                        child: Text(managementText(context, 'Accept')),
                      ),
                    if (_shownProposal != null)
                      TextButton(
                        onPressed: () => setState(() => _shownProposal = null),
                        child: Text(managementText(context, 'Discard')),
                      ),
                    if (runner.busy)
                      TextButton(
                        onPressed: runner.cancel,
                        child: Text(managementText(context, 'Cancel')),
                      ),
                    if (runner.sessionId case final id?)
                      TextButton(
                        onPressed: () => widget.onOpenChat(id),
                        child: Text(managementText(context, 'Open in Chat')),
                      ),
                    TextButton(
                      onPressed: widget.onClose,
                      child: Text(managementText(context, 'Close')),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// What goes and what comes, line by line.
class _Difference extends StatelessWidget {
  const _Difference({required this.before, required this.after});

  final String before;
  final String after;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final style = Theme.of(context).textTheme.bodySmall
        ?.copyWith(fontFamily: 'JetBrains Mono');
    Widget lines(String text, String sign, Color color) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final line in text.split('\n'))
          ColoredBox(
            color: color.withValues(alpha: 0.14),
            child: Text('$sign $line', style: style),
          ),
      ],
    );
    return ConstrainedBox(
      constraints: const BoxConstraints(maxHeight: 240),
      child: SingleChildScrollView(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (before.isNotEmpty) lines(before, '-', colors.error),
            if (after.isNotEmpty) lines(after, '+', colors.primary),
          ],
        ),
      ),
    );
  }
}
