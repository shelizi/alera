import 'dart:math' as math;

import 'package:flutter/material.dart';

import 'management_agent_options.dart';
import 'management_localizations.dart';
import 'management_transcript_line.dart';

/// Opens [builder] above [anchor], aligned with its right edge, or [below] it
/// from its left edge.
Future<void> showManagementPopover(
  BuildContext anchor, {
  required double width,
  bool below = false,
  required WidgetBuilder builder,
}) {
  final box = anchor.findRenderObject()! as RenderBox;
  final overlay = Navigator.of(anchor).overlay!.context.findRenderObject()!;
  final target = box.localToGlobal(Offset.zero, ancestor: overlay) & box.size;
  // A route is outside of the locale and the theme around the anchor.
  final locale = managementLocale(anchor);
  final themes = InheritedTheme.capture(
    from: anchor,
    to: Navigator.of(anchor).context,
  );
  return showGeneralDialog<void>(
    context: anchor,
    barrierDismissible: true,
    barrierLabel: MaterialLocalizations.of(anchor).modalBarrierDismissLabel,
    barrierColor: Colors.transparent,
    transitionDuration: const Duration(milliseconds: 100),
    pageBuilder: (context, _, _) => themes.wrap(
      ManagementLocaleScope(
        locale: locale,
        // The keyboard must not cover what is being searched.
        child: Padding(
          padding: EdgeInsets.only(
            bottom: MediaQuery.viewInsetsOf(context).bottom,
          ),
          child: CustomSingleChildLayout(
            delegate: below
                ? _BelowAnchor(target, width)
                : _AboveAnchor(target, width),
            child: Builder(builder: builder),
          ),
        ),
      ),
    ),
    transitionBuilder: (_, animation, _, child) =>
        FadeTransition(opacity: animation, child: child),
  );
}

class _AboveAnchor extends SingleChildLayoutDelegate {
  const _AboveAnchor(this.target, this.width);
  final Rect target;
  final double width;

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) {
    final widest = math.min(width, constraints.maxWidth - 16);
    final room = math.min(target.top, constraints.maxHeight) - 12;
    return BoxConstraints(
      minWidth: widest,
      maxWidth: widest,
      maxHeight: math.max(120, math.min(room, 420)),
    );
  }

  @override
  Offset getPositionForChild(Size size, Size child) => Offset(
    (target.right - child.width).clamp(
      8,
      math.max(8, size.width - child.width - 8),
    ),
    math.max(8, math.min(target.top, size.height) - child.height - 4),
  );

  @override
  bool shouldRelayout(_AboveAnchor oldDelegate) =>
      target != oldDelegate.target || width != oldDelegate.width;
}

class _BelowAnchor extends SingleChildLayoutDelegate {
  const _BelowAnchor(this.target, this.width);
  final Rect target;
  final double width;

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) {
    final widest = math.min(width, constraints.maxWidth - 16);
    final room = constraints.maxHeight - target.bottom - 12;
    // Above a keyboard it may cover the anchor, but never less than a few rows.
    final least = math.min(240.0, constraints.maxHeight - 16);
    return BoxConstraints(
      minWidth: widest,
      maxWidth: widest,
      maxHeight: math.max(least, math.min(room, 420)),
    );
  }

  @override
  Offset getPositionForChild(Size size, Size child) => Offset(
    target.left.clamp(8, math.max(8, size.width - child.width - 8)),
    math.max(8, math.min(target.bottom + 4, size.height - child.height - 8)),
  );

  @override
  bool shouldRelayout(_BelowAnchor oldDelegate) =>
      target != oldDelegate.target || width != oldDelegate.width;
}

/// Everything about who answers: the Agent at the left, its models beside it,
/// how hard it thinks and any other option below.
class ManagementAgentPicker extends StatefulWidget {
  const ManagementAgentPicker({
    super.key,
    required this.agents,
    required this.agent,
    required this.agentName,
    required this.agentTooltip,
    required this.options,
    required this.unavailable,
    required this.touch,
    required this.onAgent,
    required this.onOption,
    this.takesOtherModels = false,
    this.icon,
    this.note,
  });

  /// Already translated. Said above the models.
  final String? note;

  /// Whether a model can be written that is not in the list.
  final bool takesOtherModels;

  /// Providers that can be chosen. Null while they are being read.
  final List<String>? agents;
  final String? agent;
  final Widget Function(String provider, double size)? icon;
  final String Function(String provider) agentName;
  final String Function(String provider) agentTooltip;
  final List<ManagementAgentOption> options;

  /// Says why there is no model to choose.
  final String unavailable;
  final bool touch;

  /// Null while the Agent cannot be changed.
  final ValueChanged<String>? onAgent;
  final void Function(ManagementAgentOption option, String value)? onOption;

  @override
  State<ManagementAgentPicker> createState() => _ManagementAgentPickerState();
}

class _ManagementAgentPickerState extends State<ManagementAgentPicker> {
  String _query = '';

  /// Follows the thumb until it is let go.
  double? _effort;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final model = widget.options.where((o) => o.isModel).firstOrNull;
    final effort = widget.options.where((o) => o.isEffort).firstOrNull;
    final others = widget.options.where(
      (o) => !o.isMode && o != model && o != effort,
    );
    final wanted = _query.trim().toLowerCase();
    final models = [
      for (final choice in model?.choices ?? const <ManagementOptionChoice>[])
        if ('${choice.name} ${choice.value}'.toLowerCase().contains(wanted))
          choice,
    ];
    final other = _query.trim();
    final offersOther =
        widget.takesOtherModels &&
        other.isNotEmpty &&
        !other.contains(RegExp(r'\s')) &&
        model != null &&
        model.choices.every((choice) => choice.value != other);
    final line = Divider(height: 1, color: colors.outlineVariant);
    final rowHeight = widget.touch ? 44.0 : 32.0;
    return Material(
      color: colors.secondaryContainer,
      elevation: 8,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(12),
        side: BorderSide(color: colors.outline),
      ),
      clipBehavior: Clip.antiAlias,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (widget.note case final note?)
            Padding(
              padding: const EdgeInsets.all(8),
              child: Text(
                note,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: colors.onSurfaceVariant,
                ),
              ),
            ),
          if (model != null &&
              (model.choices.length > 8 || widget.takesOtherModels)) ...[
            TextField(
              key: const ValueKey('management-model-search'),
              autofocus: !widget.touch,
              style: managementBody(context),
              decoration: InputDecoration(
                hintText: managementText(
                  context,
                  widget.takesOtherModels
                      ? 'Search or write a model…'
                      : 'Search models…',
                ),
                isDense: true,
                filled: false,
                border: InputBorder.none,
                enabledBorder: InputBorder.none,
                focusedBorder: InputBorder.none,
                contentPadding: const EdgeInsets.all(10),
              ),
              onChanged: (value) => setState(() => _query = value),
            ),
            line,
          ],
          Flexible(
            child: IntrinsicHeight(
              child: Row(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (widget.agents?.isNotEmpty ?? true) ...[
                    _rail(context),
                    VerticalDivider(width: 1, color: colors.outlineVariant),
                  ],
                  Expanded(
                    child: SingleChildScrollView(
                      primary: false,
                      padding: const EdgeInsets.all(4),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          if (offersOther)
                            _choice(
                              context,
                              (
                                value: other,
                                name: managementText(context, 'Use {name}', {
                                  'name': other,
                                }),
                                description: '',
                              ),
                              model,
                              rowHeight,
                            ),
                          if (model == null || models.isEmpty && !offersOther)
                            Padding(
                              padding: const EdgeInsets.all(8),
                              child: Text(
                                model == null
                                    ? widget.unavailable
                                    : managementText(
                                        context,
                                        'No models match your search.',
                                      ),
                                style: theme.textTheme.bodySmall?.copyWith(
                                  color: colors.onSurfaceVariant,
                                ),
                              ),
                            )
                          else
                            for (final choice in models)
                              _choice(context, choice, model, rowHeight),
                        ],
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ),
          if (effort != null && effort.choices.length > 1) ...[
            line,
            _effortRow(context, effort),
          ],
          for (final option in others) ...[line, _otherRow(context, option)],
        ],
      ),
    );
  }

  Widget _rail(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final agents = widget.agents;
    final size = widget.touch ? 44.0 : 32.0;
    if (agents == null) {
      return SizedBox(
        width: size + 8,
        child: const Padding(
          padding: EdgeInsets.only(top: 12),
          child: Align(
            alignment: Alignment.topCenter,
            child: ManagementSpinner(),
          ),
        ),
      );
    }
    return SingleChildScrollView(
      primary: false,
      padding: const EdgeInsets.all(4),
      child: Column(
        children: [
          for (final agent in agents)
            Semantics(
              selected: agent == widget.agent,
              child: IconButton(
                key: ValueKey('management-agent-$agent'),
                tooltip: widget.agentTooltip(agent),
                onPressed: widget.onAgent == null
                    ? null
                    : () => widget.onAgent!(agent),
                padding: EdgeInsets.zero,
                constraints: BoxConstraints.tightFor(width: size, height: size),
                style: IconButton.styleFrom(
                  tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                  backgroundColor: agent == widget.agent
                      ? colors.onSurface.withValues(alpha: 0.14)
                      : null,
                  shape: RoundedRectangleBorder(
                    borderRadius: BorderRadius.circular(8),
                  ),
                ),
                icon:
                    widget.icon?.call(agent, 16) ??
                    Text(
                      widget.agentName(agent).characters.take(2).toString(),
                      style: Theme.of(context).textTheme.bodySmall?.copyWith(
                        color: agent == widget.agent
                            ? colors.onSurface
                            : colors.onSurfaceVariant,
                        fontWeight: FontWeight.w600,
                      ),
                    ),
              ),
            ),
        ],
      ),
    );
  }

  Widget _choice(
    BuildContext context,
    ManagementOptionChoice choice,
    ManagementAgentOption option,
    double height,
  ) {
    final theme = Theme.of(context);
    final current = choice.value == option.value;
    final row = InkWell(
      onTap: widget.onOption == null || current
          ? null
          : () => widget.onOption!(option, choice.value),
      borderRadius: BorderRadius.circular(8),
      child: Container(
        height: height,
        padding: const EdgeInsets.symmetric(horizontal: 8),
        child: Row(
          children: [
            Expanded(
              child: Text(
                choice.name,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: managementBody(context),
              ),
            ),
            if (current)
              Icon(
                Icons.check,
                size: 14,
                color: theme.colorScheme.onSurfaceVariant,
              ),
          ],
        ),
      ),
    );
    return Semantics(
      selected: current,
      child: choice.description.isEmpty
          ? row
          : Tooltip(
              message: choice.description,
              waitDuration: const Duration(milliseconds: 400),
              child: row,
            ),
    );
  }

  Widget _effortRow(BuildContext context, ManagementAgentOption option) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final at = math.max(
      0,
      option.choices.indexWhere((choice) => choice.value == option.value),
    );
    final shown = (_effort ?? at.toDouble()).clamp(
      0.0,
      option.choices.length - 1.0,
    );
    return Padding(
      padding: const EdgeInsets.fromLTRB(12, 4, 8, 4),
      child: Row(
        children: [
          SizedBox(
            width: 88,
            child: Text(
              option.choices[shown.round()].name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall?.copyWith(
                color: colors.onSurface,
                fontWeight: FontWeight.w500,
              ),
            ),
          ),
          Expanded(
            child: SliderTheme(
              data: SliderThemeData(
                trackHeight: 14,
                activeTrackColor: colors.primary,
                inactiveTrackColor: colors.primary.withValues(alpha: 0.2),
                thumbColor: colors.surface,
                overlayShape: SliderComponentShape.noOverlay,
                thumbShape: const RoundSliderThumbShape(enabledThumbRadius: 9),
                activeTickMarkColor: colors.onPrimary,
                inactiveTickMarkColor: colors.onSurfaceVariant,
              ),
              child: SizedBox(
                height: widget.touch ? 44 : 28,
                child: Slider(
                  key: ValueKey('management-config-${option.id}'),
                  value: shown.toDouble(),
                  max: option.choices.length - 1.0,
                  divisions: option.choices.length - 1,
                  semanticFormatterCallback: (value) =>
                      option.choices[value.round()].name,
                  onChanged: widget.onOption == null
                      ? null
                      : (value) => setState(() => _effort = value),
                  onChangeEnd: (value) {
                    setState(() => _effort = null);
                    final chosen = option.choices[value.round()].value;
                    if (chosen != option.value) {
                      widget.onOption?.call(option, chosen);
                    }
                  },
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _otherRow(BuildContext context, ManagementAgentOption option) {
    final theme = Theme.of(context);
    return PopupMenuButton<String>(
      key: ValueKey('management-config-${option.id}'),
      enabled: widget.onOption != null,
      tooltip: option.name,
      initialValue: option.value,
      itemBuilder: (context) => [
        for (final choice in option.choices)
          PopupMenuItem(value: choice.value, child: Text(choice.name)),
      ],
      onSelected: (value) {
        if (value != option.value) widget.onOption?.call(option, value);
      },
      child: Container(
        constraints: BoxConstraints(minHeight: widget.touch ? 44 : 32),
        padding: const EdgeInsets.symmetric(horizontal: 12),
        child: Row(
          children: [
            Expanded(
              child: Text(option.name, style: theme.textTheme.bodySmall),
            ),
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 160),
              child: Text(
                option.valueName,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.onSurface,
                ),
              ),
            ),
            const Icon(Icons.expand_more, size: 14),
          ],
        ),
      ),
    );
  }
}
