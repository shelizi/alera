import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'management_adapter_labels.dart';
import 'management_agent_options.dart';
import 'management_attachments.dart';
import 'management_cache_time.dart';
import 'management_composer_editor.dart';
import 'management_localizations.dart';
import 'management_next_message.dart';
import 'management_picture_paste.dart';
import 'management_project_tag.dart';
import 'management_send_button.dart';
import 'management_suggestions.dart';
import 'management_transcript_line.dart';
import 'management_turn_status.dart';

Widget buildManagementComposerBox(
  BuildContext context, {
  required bool editing,
  required bool busy,
  required VoidCallback onCancelEdit,
  required List<ManagementAttachment> attached,
  required bool localFiles,
  required bool picturesAsLinks,
  required ValueChanged<ManagementAttachment> onRemoveAttachment,
  required Widget draftField,
  required bool configPending,
  required String? configChangeError,
  required Widget footer,
  bool offline = false,
}) => Container(
  padding: const EdgeInsets.all(6),
  decoration: BoxDecoration(
    color: Theme.of(context).colorScheme.surfaceContainerHighest,
    borderRadius: BorderRadius.circular(14),
    border: Border.all(color: Theme.of(context).colorScheme.outline),
  ),
  child: Material(
    type: MaterialType.transparency,
    child: Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (editing)
          Padding(
            padding: const EdgeInsets.fromLTRB(8, 2, 2, 0),
            child: Row(
              children: [
                Expanded(
                  child: ManagementText(
                    'Sending replaces this message and removes everything after it. Changed files stay as they are.',
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ),
                TextButton(
                  onPressed: busy ? null : onCancelEdit,
                  child: const ManagementText('Cancel Edit'),
                ),
              ],
            ),
          ),
        if (attached.isNotEmpty)
          Padding(
            padding: const EdgeInsets.fromLTRB(6, 6, 6, 0),
            child: ManagementAttachmentChips(
              items: attached,
              localFiles: localFiles,
              picturesAsLinks: picturesAsLinks,
              onRemove: onRemoveAttachment,
            ),
          ),
        draftField,
        if (configPending || configChangeError != null)
          Padding(
            padding: const EdgeInsets.fromLTRB(8, 0, 8, 4),
            child: ManagementText(
              configPending ? 'Changing model settings…' : configChangeError!,
              style: Theme.of(context).textTheme.bodySmall?.copyWith(
                color: Theme.of(context).colorScheme.onSurfaceVariant,
              ),
            ),
          ),
        if (offline) const ManagementOfflineSendNote(),
        footer,
      ],
    ),
  ),
);

/// Attachments and permissions at the left, who answers at the right.
Widget buildManagementComposerFooter(
  BuildContext context, {
  required ManagementJson status,
  required ManagementJson view,
  required Object? provider,
  required bool archived,
  required bool touch,
  required bool canControl,
  bool offline = false,
  required bool hasPickFiles,
  required VoidCallback? onPickFiles,
  required void Function(ManagementAgentOption option, String value)? setOption,
  required ManagementProjectRef? project,
  required VoidCallback onRemoveProject,
  required Widget Function(String provider, double size)? agentIcon,
  required String modelUnavailable,
  required Future<void> Function(BuildContext anchor) onOpenPicker,
  required Widget primaryAction,
}) {
  final options = ManagementAgentOption.listFrom(status['configOptions']);
  final model = options.where((o) => o.isModel).firstOrNull;
  final effort = options.where((o) => o.isEffort).firstOrNull;
  final mode = options
      .where((o) => o.isMode && o.choices.length > 1)
      .firstOrNull;
  final agent = managementProviderName(provider);
  final size = touch ? 40.0 : 28.0;
  return Row(
    children: [
      if (hasPickFiles && view['chatVersion'] == 1)
        IconButton(
          tooltip: managementText(context, 'Attach Files'),
          iconSize: 18,
          padding: EdgeInsets.zero,
          constraints: BoxConstraints.tightFor(width: size, height: size),
          style: IconButton.styleFrom(
            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
            foregroundColor: Theme.of(context).colorScheme.onSurfaceVariant,
          ),
          onPressed: canControl && !archived ? onPickFiles : null,
          icon: const Icon(Icons.add),
        ),
      if (mode != null)
        ManagementModeButton(
          key: ValueKey('management-config-${mode.id}'),
          option: mode,
          touch: touch,
          onChosen: setOption == null
              ? null
              : (value) => setOption(mode, value),
        ),
      if (project != null)
        Flexible(
          child: ManagementProjectTag(
            name: project.name,
            onRemove: onRemoveProject,
          ),
        ),
      const SizedBox(width: 6),
      Expanded(
        child: Align(
          alignment: Alignment.centerRight,
          child: Builder(
            builder: (anchor) => ManagementModelPill(
              key: const ValueKey('management-quick-agent'),
              agent: agent,
              icon: provider is String ? agentIcon?.call(provider, 12) : null,
              model: model?.valueName,
              effort: effort?.valueName,
              tooltip: [
                managementText(context, 'Agent: {agent}', {'agent': agent}),
                if (model == null) modelUnavailable,
              ].join('\n'),
              touch: touch,
              onPressed: offline ? null : () => unawaited(onOpenPicker(anchor)),
            ),
          ),
        ),
      ),
      ManagementContextRing(usage: status['usage']),
      if (ManagementCache.fromJson(view['cache']) case final cache?)
        Flexible(
          child: ManagementCacheTime(cache: cache, sized: !touch),
        ),
      const SizedBox(width: 4),
      primaryAction,
    ],
  );
}

Widget buildManagementDraftField({
  required String sessionId,
  required TextEditingController draft,
  required FocusNode draftFocus,
  required bool touch,
  required bool single,
  required bool archived,
  required bool enabled,
  required bool chatV1,
  required bool hasFindFiles,
  required String phase,
  required bool editing,
  required bool busy,
  required bool hasProject,
  required ManagementSuggestionModel suggestions,
  required VoidCallback onNewLine,
  required VoidCallback onInterruptAndSend,
  required ValueChanged<ManagementSuggestion> onChooseSuggestion,
  required VoidCallback onStopEditing,
  required VoidCallback onClearProject,
  required VoidCallback? cancelTurn,
  required bool Function() takeNextMessage,
  required KeyEventResult Function(int step) recallStep,
  required VoidCallback onSubmitDraft,
  required String? Function() nextMessage,
  required Future<List<ManagementAttachment>> Function()? pastedFiles,
  required Future<bool> Function()? hasPastedFiles,
  required bool pastesPictures,
  required ValueChanged<List<ManagementAttachment>> onAttach,
  required void Function(Future<List<ManagementAttachment>> Function() choose)
  onTakePictures,
}) => Focus(
  canRequestFocus: false,
  onKeyEvent: (_, event) {
    final keyboard = HardwareKeyboard.instance;
    if (touch ||
        keyboard.isShiftPressed ||
        (draft.value.composing.isValid && !draft.value.composing.isCollapsed)) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    if (keyboard.isControlPressed ||
        keyboard.isAltPressed ||
        keyboard.isMetaPressed) {
      if (key != LogicalKeyboardKey.enter) return KeyEventResult.ignored;
      if (event is KeyDownEvent) {
        keyboard.isAltPressed ? onNewLine() : onInterruptAndSend();
      }
      return KeyEventResult.handled;
    }
    if (suggestions.items.isNotEmpty && event is! KeyUpEvent) {
      switch (key) {
        case LogicalKeyboardKey.arrowUp:
          suggestions.move(-1);
          return KeyEventResult.handled;
        case LogicalKeyboardKey.arrowDown:
          suggestions.move(1);
          return KeyEventResult.handled;
        case LogicalKeyboardKey.escape:
          suggestions.dismiss();
          return KeyEventResult.handled;
        case LogicalKeyboardKey.enter || LogicalKeyboardKey.tab
            when key == LogicalKeyboardKey.tab ||
                !suggestions.completes(draft.value):
          onChooseSuggestion(suggestions.items[suggestions.selected]);
          return KeyEventResult.handled;
      }
    }
    if (editing && event is KeyDownEvent && key == LogicalKeyboardKey.escape) {
      if (!busy) onStopEditing();
      return KeyEventResult.handled;
    }
    if (event is KeyDownEvent &&
        key == LogicalKeyboardKey.escape &&
        hasProject) {
      onClearProject();
      return KeyEventResult.handled;
    }
    if (event is KeyDownEvent &&
        key == LogicalKeyboardKey.escape &&
        cancelTurn != null) {
      cancelTurn();
      return KeyEventResult.handled;
    }
    if (event is KeyDownEvent &&
        managementTakesNextMessage(key) &&
        takeNextMessage()) {
      return KeyEventResult.handled;
    }
    if (event is! KeyUpEvent && key == LogicalKeyboardKey.arrowUp) {
      return recallStep(-1);
    }
    if (event is! KeyUpEvent && key == LogicalKeyboardKey.arrowDown) {
      return recallStep(1);
    }
    if (key != LogicalKeyboardKey.enter) return KeyEventResult.ignored;
    if (event is KeyDownEvent) onSubmitDraft();
    return KeyEventResult.handled;
  },
  child: Actions(
    actions: {
      if (pastedFiles != null && chatV1)
        PasteTextIntent: ManagementPasteFilesAction(
          pastedFiles,
          onAttach,
          failed: pastesPictures
              ? (error) => onTakePictures(() => Future.error(error))
              : null,
        ),
    },
    // The suggestion goes as soon as something is written.
    child: ListenableBuilder(
      listenable: draft,
      builder: (context, _) {
        final hint = nextMessage();
        return TextField(
          key: ValueKey('management-agent-input-$sessionId'),
          focusNode: draftFocus,
          controller: draft,
          minLines: 2,
          maxLines: touch ? 8 : 14,
          style: managementBody(context),
          contentInsertionConfiguration: pastesPictures
              ? managementPictureInsertion(onTakePictures)
              : null,
          contextMenuBuilder: (_, field) => pastesPictures
              ? ManagementPasteMenu(
                  field: field,
                  hasFiles: hasPastedFiles!,
                  files: pastedFiles!,
                  take: onTakePictures,
                )
              : managementTextMenu(field),
          enabled: enabled,
          decoration: InputDecoration(
            hintText:
                hint ??
                managementText(
                  context,
                  phase == 'cancelling'
                      ? 'Queue a message to run after the stop'
                      : !hasFindFiles
                      ? 'Ask anything, / for commands'
                      : single
                      ? 'Ask anything, @ or /'
                      : 'Ask anything, @ to mention files, / for commands',
                ),
            suffixIcon: touch && hint != null
                ? ManagementNextMessageButton(
                    key: const Key('management-chat-suggestion'),
                    onPressed: takeNextMessage,
                  )
                : null,
            filled: false,
            border: InputBorder.none,
            enabledBorder: InputBorder.none,
            focusedBorder: InputBorder.none,
            disabledBorder: InputBorder.none,
            contentPadding: const EdgeInsets.fromLTRB(8, 6, 8, 6),
            isDense: true,
          ),
        );
      },
    ),
  ),
);

/// One round button: Send, or Stop while a turn runs and nothing is written.
Widget buildManagementPrimaryAction({
  required TextEditingController draft,
  required bool hasAttachments,
  required String phase,
  required bool working,
  required bool touch,
  required bool editing,
  required bool canSubmitDraft,
  required bool canQueueDraft,
  required VoidCallback? cancelTurn,
  required VoidCallback onSubmitDraft,
}) => ListenableBuilder(
  listenable: draft,
  builder: (context, _) {
    final empty = draft.text.trim().isEmpty && !hasAttachments;
    final stop = empty && (phase == 'running' || phase == 'queued');
    return ManagementSendButton(
      stops: stop,
      touch: touch,
      sendTooltip: working && !touch
          ? managementText(
              context,
              'Queue Message ({shortcut} to interrupt and send)',
              {
                'shortcut': defaultTargetPlatform == TargetPlatform.macOS
                    ? '⌘ Enter'
                    : 'Ctrl+Enter',
              },
            )
          : null,
      onPressed: stop
          ? cancelTurn
          : !empty && (canSubmitDraft || (!editing && canQueueDraft))
          ? onSubmitDraft
          : null,
    );
  },
);

/// Beside a Send button that waits for the Host.
class ManagementOfflineSendNote extends StatelessWidget {
  const ManagementOfflineSendNote({
    super.key,
    this.text = 'Offline. You can send after reconnecting.',
  });
  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    key: const Key('management-offline-send-note'),
    padding: const EdgeInsets.fromLTRB(8, 0, 8, 4),
    child: ManagementText(
      text,
      style: Theme.of(context).textTheme.bodySmall
          ?.copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant),
    ),
  );
}
