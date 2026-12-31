import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// What the surrounding app knows about the editor beside the chat.
abstract interface class ManagementEditorContextSource implements Listenable {
  /// What the next message carries, or null when nothing is open or the user
  /// left it out.
  ManagementEditorContext? get attached;

  /// The last message had no room for what was attached.
  bool get droppedLast;

  /// Leaves [attached] out of the next message, unless another tab comes first.
  void dismiss();

  /// Takes the text of a file that looks like a secret into the next message.
  void attachSecret();

  /// [words] with what the next message carries, which counts as sent to
  /// [conversation].
  /// A null [conversation] is one that may not keep what it was sent.
  String compose(String words, {required String? conversation, int maxBytes});

  /// [conversation] may not have received what was sent to it.
  void forget(String conversation);

  /// Whether the change that [editId] asked for can still be looked at.
  bool canReview(String editId);

  /// Shows [proposal] against the text it was asked about, to accept or not.
  Future<void> review(String editId, String proposal);

  /// The request that [conversation] is to scroll to, once.
  String? wanted(String conversation);

  void shown();

  /// Shows the file and lines of [context] again.
  void open(ManagementEditorContext context);
}

/// Lets the cards of a chat open their file.
class ManagementEditorContextScope extends InheritedWidget {
  const ManagementEditorContextScope({
    super.key,
    required this.source,
    required super.child,
  });

  final ManagementEditorContextSource? source;

  static ManagementEditorContextSource? of(BuildContext context) => context
      .dependOnInheritedWidgetOfExactType<ManagementEditorContextScope>()
      ?.source;

  @override
  bool updateShouldNotify(ManagementEditorContextScope old) =>
      source != old.source;
}

Widget withManagementEditorContextBar(
  ManagementEditorContextSource? source,
  Widget composer,
) => Column(
  mainAxisSize: MainAxisSize.min,
  crossAxisAlignment: CrossAxisAlignment.stretch,
  children: [
    ManagementEditorContextBar(source: source),
    composer,
  ],
);

/// The label above the composer. Takes no room while there is nothing to say.
class ManagementEditorContextBar extends StatelessWidget {
  const ManagementEditorContextBar({super.key, required this.source});

  final ManagementEditorContextSource? source;

  @override
  Widget build(BuildContext context) {
    final source = this.source;
    if (source == null) return const SizedBox.shrink();
    return ListenableBuilder(
      listenable: source,
      builder: (context, _) => switch (source.attached) {
        final attached? => Padding(
          padding: const EdgeInsets.fromLTRB(6, 4, 6, 0),
          child: ManagementEditorContextCard(
            key: const Key('management-editor-context'),
            attached,
            onRemove: source.dismiss,
            onAttachSecret: attached.secret && attached.selection.isEmpty
                ? source.attachSecret
                : null,
            dropped: source.droppedLast,
          ),
        ),
        null => const SizedBox.shrink(),
      },
    );
  }
}

/// One attached file, with its lines. It unfolds to what was taken along.
class ManagementEditorContextCard extends StatefulWidget {
  const ManagementEditorContextCard(
    this.attached, {
    super.key,
    this.onRemove,
    this.onAttachSecret,
    this.dropped = false,
  });

  final VoidCallback? onAttachSecret;
  final bool dropped;

  final ManagementEditorContext attached;
  final VoidCallback? onRemove;

  @override
  State<ManagementEditorContextCard> createState() =>
      _ManagementEditorContextCardState();
}

class _ManagementEditorContextCardState
    extends State<ManagementEditorContextCard> {
  bool _unfolded = false;

  String _label(BuildContext context) {
    final attached = widget.attached;
    final start = attached.selectionStart;
    final end = attached.selectionEnd;
    final values = {'name': attached.fileName, 'start': start, 'end': end};
    final label = start == null || end == null
        ? attached.fileName
        : start == end
        ? managementText(context, '{name}, line {start}', values)
        : managementText(context, '{name}, lines {start}-{end}', values);
    return [
      label,
      if (attached.unsaved) managementText(context, 'Unsaved'),
      if (start != null && attached.selection.isEmpty)
        managementText(context, 'Selection not attached'),
      if (widget.dropped)
        managementText(context, 'The last message was too long to take this'),
    ].join(' · ');
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final attached = widget.attached;
    final source = ManagementEditorContextScope.of(context);
    final details = <(String, String)>[
      if (attached.selection.isNotEmpty) ('Selected Text', attached.selection),
    ];
    return Container(
      margin: const EdgeInsets.only(bottom: 2),
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: colors.outlineVariant),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Flexible(
                child: Tooltip(
                  message: attached.path,
                  child: InkWell(
                    borderRadius: BorderRadius.circular(8),
                    onTap: source == null ? null : () => source.open(attached),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 8,
                        vertical: 4,
                      ),
                      child: Row(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Icon(
                            Icons.description_outlined,
                            size: 14,
                            color: colors.onSurfaceVariant,
                          ),
                          const SizedBox(width: 4),
                          Flexible(
                            child: Text(
                              _label(context),
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: theme.textTheme.bodySmall,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
              if (details.isNotEmpty)
                IconButton(
                  tooltip: managementText(
                    context,
                    _unfolded ? 'Show Less' : 'Show More',
                  ),
                  onPressed: () => setState(() => _unfolded = !_unfolded),
                  iconSize: 14,
                  visualDensity: VisualDensity.compact,
                  icon: Icon(_unfolded ? Icons.expand_less : Icons.expand_more),
                ),
              if (widget.onAttachSecret case final attach?)
                TextButton(
                  onPressed: attach,
                  child: Text(managementText(context, 'Attach Anyway')),
                ),
              if (widget.onRemove case final remove?)
                IconButton(
                  tooltip: managementText(context, 'Leave Out This Time'),
                  onPressed: remove,
                  iconSize: 14,
                  visualDensity: VisualDensity.compact,
                  icon: const Icon(Icons.close),
                ),
            ],
          ),
          if (_unfolded)
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 180),
              child: SingleChildScrollView(
                padding: const EdgeInsets.fromLTRB(8, 0, 8, 6),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    for (final (title, text) in details) ...[
                      Text(
                        managementText(context, title),
                        style: theme.textTheme.labelSmall,
                      ),
                      SelectableText(text, style: theme.textTheme.bodySmall),
                      const SizedBox(height: 4),
                    ],
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }
}

/// Under an answer that proposes a change for the editor.
class ManagementEditReviewButton extends StatelessWidget {
  const ManagementEditReviewButton(this.reply, {super.key});

  final String reply;

  @override
  Widget build(BuildContext context) {
    final source = ManagementEditorContextScope.of(context);
    final parsed = managementEditReply(reply);
    final id = parsed.editId;
    if (source == null || id == null || !source.canReview(id)) {
      return const SizedBox.shrink();
    }
    return Align(
      alignment: AlignmentDirectional.centerStart,
      child: TextButton(
        onPressed: () => source.review(id, parsed.proposal!),
        child: Text(managementText(context, 'Review Change')),
      ),
    );
  }
}
