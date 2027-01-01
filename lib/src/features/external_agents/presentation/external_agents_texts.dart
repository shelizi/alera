import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/external_agents/domain/dot_instructions.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_fold.dart';
import 'package:alera/src/features/external_agents/presentation/external_agents_row.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

/// What the user pastes into Dot: how to watch, and what it may do.
class const ExternalTextsGroup({
  super.key,
  required final bool useSubagents,
  required final String channelName,
  required final ValueChanged<bool>? onUseSubagents,
}) extends StatefulWidget {
  @override
  State<ExternalTextsGroup> createState() => _ExternalTextsGroupState();
}

class _ExternalTextsGroupState extends State<ExternalTextsGroup> {
  bool _open = false;

  @override
  Widget build(BuildContext context) {
    final useSubagents = widget.useSubagents;
    final channelName = widget.channelName;
    final onUseSubagents = widget.onUseSubagents;
    final channel = channelName.trim().replaceFirst('#', '');
    final instructions = context.trTemplate(
      useSubagents
          ? dotInstructionsWithSubagents
          : dotInstructionsWithoutSubagents,
      <String, String>{
        'channel': channel.isEmpty ? context.tr('channel-name') : channel,
      },
    );
    final consent = context.tr(
      useSubagents ? dotConsentWithSubagents : dotConsentWithoutSubagents,
    );
    return ExternalFold(
      id: 'texts',
      title: 'Text For Dot',
      open: _open,
      onToggle: () => setState(() => _open = !_open),
      children: <Widget>[
        ExternalRow(
          title: context.tr('Let Dot Start Subagents'),
          details: <Widget>[
            ExternalNote(
              context.tr('Copy the text again after you change this.'),
            ),
          ],
          controls: <Widget>[
            Switch(
              key: const ValueKey('external-use-subagents'),
              value: useSubagents,
              onChanged: onUseSubagents,
            ),
          ],
        ),
        _CopyBlock(
          id: 'instructions',
          title: context.tr('Watching Instructions'),
          note: context.tr('Paste all of it to Dot.'),
          text: instructions,
        ),
        _CopyBlock(
          id: 'consent',
          title: context.tr('Permission Text'),
          note: context.tr(
            'Say this in your own chat with Dot, so it can work without asking each time. Do not allow more than this.',
          ),
          text: consent,
        ),
      ],
    );
  }
}

class const _CopyBlock({
  required final String id,
  required final String title,
  required final String note,
  required final String text,
}) extends StatefulWidget {
  @override
  State<_CopyBlock> createState() => _CopyBlockState();
}

class _CopyBlockState extends State<_CopyBlock> {
  /// What was copied, so that another text offers to be copied again.
  String? _copied;

  Future<void> _copy() async {
    final text = widget.text;
    await Clipboard.setData(ClipboardData(text: text));
    if (mounted) setState(() => _copied = text);
  }

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .stretch,
    children: <Widget>[
      ExternalRow(
        title: widget.title,
        details: <Widget>[ExternalNote(widget.note)],
        controls: <Widget>[
          OutlinedButton(
            key: ValueKey('external-copy-${widget.id}'),
            onPressed: _copy,
            child: Text(context.tr(_copied == widget.text ? 'Copied' : 'Copy')),
          ),
        ],
      ),
      Container(
        constraints: const BoxConstraints(maxHeight: 180),
        margin: const EdgeInsets.fromLTRB(
          AleraTokens.space16,
          0,
          AleraTokens.space16,
          AleraTokens.space16,
        ),
        padding: const EdgeInsets.all(AleraTokens.space12),
        decoration: BoxDecoration(
          color: AleraTokens.surface,
          borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
          border: Border.all(color: AleraTokens.borderSubtle),
        ),
        child: SingleChildScrollView(child: SelectableText(widget.text)),
      ),
    ],
  );
}
