import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

import 'management_localizations.dart';
import 'management_transcript_line.dart' show ManagementSpinner;

/// Compact pill showing the active Agent's model and thinking level, or
/// `'Model'` when unread. Shared by Mobile, Classic, and Web.
class TerminalModelChip extends StatelessWidget {
  const TerminalModelChip({
    super.key,
    required this.state,
    required this.onTap,
    this.loading = false,
  });

  final TerminalModelMenuState? state;
  final VoidCallback? onTap;
  final bool loading;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final label = state?.chipLabel ?? managementText(context, 'Model');
    final pending = state?.pending != null;
    final failed = !pending && state?.lastResult?.status == 'failed';
    return Material(
      color: pending ? scheme.primaryContainer : scheme.surfaceContainerHigh,
      borderRadius: BorderRadius.circular(999),
      child: InkWell(
        key: const Key('terminal-model-chip'),
        borderRadius: BorderRadius.circular(999),
        onTap: onTap,
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(999),
            border: Border.all(
              color: pending ? scheme.primary : scheme.outlineVariant,
            ),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            spacing: 5,
            children: [
              if (loading || pending)
                SizedBox(
                  width: 12,
                  height: 12,
                  child: ManagementSpinner.indeterminate(
                    size: 12,
                    strokeWidth: 1.5,
                    color: scheme.primary,
                  ),
                )
              else if (failed)
                Icon(Icons.error_outline, size: 14, color: scheme.error)
              else
                Icon(Icons.tune, size: 14, color: scheme.onSurfaceVariant),
              ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 160),
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.labelSmall?.copyWith(
                    color: scheme.onSurface,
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

/// Opens a bottom sheet letting the user inspect and switch the detected
/// Agent's model and thinking level directly via the Host.
Future<void> showTerminalModelSheet(
  BuildContext context, {
  required Future<TerminalModelMenuState> Function() load,
  required Future<void> Function(String? model, String? effort) onSubmit,
  required Future<void> Function() onCancel,
  Stream<void>? changes,
}) {
  final locale = managementLocale(context);
  return showModalBottomSheet<void>(
    context: context,
    isScrollControlled: true,
    showDragHandle: true,
    builder: (_) => ManagementLocaleScope(
      locale: locale,
      child: _TerminalModelSheet(
        load: load,
        onSubmit: onSubmit,
        onCancel: onCancel,
        changes: changes,
      ),
    ),
  );
}

class _TerminalModelSheet extends StatefulWidget {
  const _TerminalModelSheet({
    required this.load,
    required this.onSubmit,
    required this.onCancel,
    this.changes,
  });

  final Future<TerminalModelMenuState> Function() load;
  final Future<void> Function(String? model, String? effort) onSubmit;
  final Future<void> Function() onCancel;
  final Stream<void>? changes;

  @override
  State<_TerminalModelSheet> createState() => _TerminalModelSheetState();
}

class _TerminalModelSheetState extends State<_TerminalModelSheet> {
  TerminalModelMenuState? _state;
  StreamSubscription<void>? _changesSub;
  String? _model;
  String? _effort;

  /// The user chose something that was not sent yet.
  bool _touched = false;
  bool _loading = true;
  bool _busy = false;

  /// The sheet closes by itself only after the switch went well, because the
  /// Host may accept it and still fail to send it.
  bool _awaitingResult = false;
  String? _error;

  @override
  void initState() {
    super.initState();
    _changesSub = widget.changes?.listen((_) {
      if (mounted && !_busy) unawaited(_refresh(silent: true));
    });
    unawaited(_refresh());
  }

  @override
  void dispose() {
    unawaited(_changesSub?.cancel());
    super.dispose();
  }

  Future<void> _refresh({bool silent = false}) async {
    if (!silent) {
      setState(() {
        _loading = true;
        _error = null;
      });
    }
    try {
      final loaded = await widget.load();
      if (!mounted) return;
      if (_awaitingResult && loaded.pending == null) {
        _awaitingResult = false;
        if (loaded.lastResult?.status != 'failed') {
          // The user may have closed it already.
          if (ModalRoute.of(context)?.isCurrent ?? false) {
            Navigator.of(context).pop();
          }
          return;
        }
        // What did not work must not look like the present setting.
        _touched = false;
      }
      setState(() {
        _state = loaded;
        if (!silent || !_touched) {
          _touched = false;
          _model = loaded.currentModel;
          _effort = loaded.currentEffort;
        }
        _loading = false;
      });
    } on Object catch (error) {
      if (!mounted) return;
      setState(() {
        _loading = false;
        _error = error.toString();
      });
    }
  }

  bool _needsLevel(TerminalModelMenuState state) =>
      state.choosesTogether &&
      _model != null &&
      _model != state.currentModel &&
      state.effortsForModel(_model).isNotEmpty &&
      !state.effortsForModel(_model).contains(_effort);

  Future<void> _submit() async {
    final state = _state;
    if (state == null || !state.canSwitch || _busy || _needsLevel(state)) {
      return;
    }
    final modelChanged = state.supportsModel && _model != state.currentModel
        ? _model
        : null;
    final together = state.choosesTogether && modelChanged != null;
    final effortChanged =
        state.supportsEffort && (together || _effort != state.currentEffort)
        ? _effort
        : null;
    if (modelChanged == null && effortChanged == null) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await widget.onSubmit(modelChanged, effortChanged);
      if (!mounted) return;
      if (widget.changes == null) {
        Navigator.of(context).pop();
        return;
      }
      setState(() {
        _busy = false;
        _awaitingResult = true;
      });
      await _refresh(silent: true);
    } on Object catch (error) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = error.toString();
      });
    }
  }

  Future<void> _cancel() async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _awaitingResult = false;
      _error = null;
    });
    try {
      await widget.onCancel();
      if (!mounted) return;
      await _refresh();
    } on Object catch (error) {
      if (!mounted) return;
      setState(() {
        _busy = false;
        _error = error.toString();
      });
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  String _pendingLabel(BuildContext context, TerminalModelPending pending) {
    if (pending.inputUnreadable) {
      return managementText(
        context,
        'Waiting: Alera cannot tell whether the Terminal input line is empty. Check the Terminal.',
      );
    }
    return switch (pending.waitReason) {
      'inputNotEmpty' => managementText(
        context,
        'Waiting: clear text in the Terminal input line first.',
      ),
      'blockedScreen' => managementText(
        context,
        'Waiting: close the prompt or menu in the Terminal first.',
      ),
      'phoneWriting' => managementText(
        context,
        'Waiting: finish typing in the Terminal first.',
      ),
      'busy' => managementText(context, 'Queued until the current turn ends.'),
      _ => switch (pending.status) {
        'picking' => managementText(
          context,
          'Selecting from the Agent menu...',
        ),
        'applying' => managementText(context, 'Sending switch command...'),
        'confirming' => managementText(context, 'Waiting for confirmation...'),
        _ => managementText(context, 'Queued until the current turn ends.'),
      },
    };
  }

  String _resultLabel(BuildContext context, TerminalModelResult result) {
    return switch (result.status) {
      'confirmed' => managementText(context, 'Confirmed'),
      'sentUnconfirmed' => managementText(context, 'Sent, Unconfirmed'),
      'cancelled' => managementText(context, 'Cancelled'),
      'failed' => [
        managementText(context, 'Switch failed: {reason}', {
          'reason': managementText(context, result.reason ?? 'Unknown error'),
        }),
        if (result.unchanged)
          managementText(context, 'The current setting was not changed.'),
      ].join(' '),
      _ => result.status,
    };
  }

  String _modelLabel(
    BuildContext context,
    TerminalModelMenuState state,
    TerminalModelChoice item,
  ) {
    final alike = state.models.where((other) => other.name == item.name);
    final cost = item.cost;
    return [
      alike.length > 1 && item.name != item.id
          ? '${item.name} (${item.id})'
          : item.name,
      if (cost != null) ...[
        if (item.paid) managementText(context, 'Paid'),
        cost == 'Free' ? managementText(context, 'Free') : cost,
      ],
    ].join(' · ');
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final state = _state;
    final efforts = state?.effortsForModel(_model) ?? const <String>[];
    final needsLevel = state != null && _needsLevel(state);
    final paid =
        state?.models.any((item) => item.id == _model && item.paid) ?? false;
    final hasChange =
        state != null &&
        state.canSwitch &&
        !needsLevel &&
        ((state.supportsModel &&
                _model != null &&
                _model != state.currentModel) ||
            (state.supportsEffort &&
                _effort != null &&
                _effort != state.currentEffort));

    return SafeArea(
      child: Padding(
        padding: EdgeInsets.fromLTRB(
          16,
          0,
          16,
          16 + MediaQuery.viewInsetsOf(context).bottom,
        ),
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: 12,
            children: [
              Row(
                children: [
                  Expanded(
                    child: Text(
                      state == null
                          ? managementText(context, 'Model and Thinking Level')
                          : '${state.agentName} · ${managementText(context, 'Model and Thinking Level')}',
                      style: theme.textTheme.titleMedium,
                    ),
                  ),
                  IconButton(
                    tooltip: managementText(context, 'Refresh'),
                    onPressed: _loading || _busy ? null : _refresh,
                    icon: const Icon(Icons.refresh, size: 18),
                  ),
                ],
              ),
              if (_loading)
                const Padding(
                  padding: EdgeInsets.symmetric(vertical: 24),
                  child: Center(child: ManagementSpinner.indeterminate()),
                )
              else if (state != null) ...[
                if (!state.canSwitch)
                  Container(
                    padding: const EdgeInsets.all(12),
                    decoration: BoxDecoration(
                      color: scheme.surfaceContainerHigh,
                      borderRadius: BorderRadius.circular(10),
                      border: Border.all(color: scheme.outlineVariant),
                    ),
                    child: Text(
                      managementText(
                        context,
                        state.supportReason ?? 'Live model switching is not supported for this Agent.',
                      ),
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: scheme.onSurfaceVariant,
                      ),
                    ),
                  ),
                if (state.canSwitch && state.persistsDefaults)
                  Container(
                    padding: const EdgeInsets.all(10),
                    decoration: BoxDecoration(
                      color: scheme.tertiaryContainer.withValues(alpha: 0.4),
                      borderRadius: BorderRadius.circular(10),
                    ),
                    child: Text(
                      managementText(
                        context,
                        'Future new sessions will also use this setting.',
                      ),
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: scheme.onSurface,
                      ),
                    ),
                  ),
                if (state.pending case final pending?)
                  Container(
                    padding: const EdgeInsets.all(10),
                    decoration: BoxDecoration(
                      color: scheme.primaryContainer.withValues(alpha: 0.45),
                      borderRadius: BorderRadius.circular(10),
                    ),
                    child: Row(
                      children: [
                        Expanded(
                          child: Text(
                            _pendingLabel(context, pending),
                            style: theme.textTheme.bodySmall,
                          ),
                        ),
                        TextButton(
                          key: const Key('terminal-model-cancel'),
                          onPressed: _busy ? null : _cancel,
                          child: Text(managementText(context, 'Cancel')),
                        ),
                      ],
                    ),
                  ),
                if (state.lastResult case final result?
                    when state.pending == null)
                  Text(
                    _resultLabel(context, result),
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: result.status == 'failed'
                          ? scheme.error
                          : scheme.onSurfaceVariant,
                    ),
                  ),
                if (state.supportsModel) ...[
                  Text(
                    managementText(context, 'Model'),
                    style: theme.textTheme.labelMedium,
                  ),
                  if (state.models.isEmpty)
                    Text(
                      state.modelsWarming
                          ? managementText(context, 'Loading models...')
                          : state.modelsProblem ??
                                managementText(
                                  context,
                                  'No model list is available for this Agent.',
                                ),
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: scheme.onSurfaceVariant,
                      ),
                    )
                  else
                    DropdownButtonFormField<String>(
                      key: const Key('terminal-model-dropdown'),
                      initialValue: state.models.any((m) => m.id == _model)
                          ? _model
                          : null,
                      isExpanded: true,
                      // A long name takes several rows instead of being cut.
                      itemHeight: null,
                      decoration: InputDecoration(
                        border: const OutlineInputBorder(),
                        hintText:
                            state.currentModel ??
                            managementText(context, 'Select Model'),
                      ),
                      items: [
                        for (final item in state.models)
                          DropdownMenuItem(
                            value: item.id,
                            child: Text(_modelLabel(context, state, item)),
                          ),
                      ],
                      onChanged: _busy
                          ? null
                          : (value) => setState(() {
                              _touched = true;
                              _model = value;
                              final nextEfforts = state.effortsForModel(value);
                              if (_effort != null &&
                                  !nextEfforts.contains(_effort)) {
                                _effort = null;
                              }
                            }),
                    ),
                  if (paid)
                    Text(
                      managementText(context, 'This model may cost money.'),
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: scheme.error,
                      ),
                    ),
                ],
                if (state.supportsEffort && efforts.isNotEmpty) ...[
                  Text(
                    managementText(context, 'Thinking Level'),
                    style: theme.textTheme.labelMedium,
                  ),
                  Wrap(
                    spacing: 8,
                    runSpacing: 8,
                    children: [
                      for (final level in efforts)
                        ChoiceChip(
                          key: Key('terminal-effort-$level'),
                          label: Text(level),
                          selected: _effort == level,
                          onSelected: _busy
                              ? null
                              : (selected) => setState(() {
                                  _touched = true;
                                  _effort = selected ? level : null;
                                }),
                        ),
                    ],
                  ),
                  if (needsLevel)
                    Text(
                      managementText(
                        context,
                        'Choose a thinking level for this model.',
                      ),
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: scheme.onSurfaceVariant,
                      ),
                    ),
                ] else if (state.canSwitch &&
                    !state.supportsEffort &&
                    state.supportReason != null)
                  Text(
                    state.supportReason!,
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: scheme.onSurfaceVariant,
                    ),
                  ),
                if (_error != null)
                  Text(
                    _error!,
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: scheme.error,
                    ),
                  ),
                Row(
                  mainAxisAlignment: MainAxisAlignment.end,
                  spacing: 8,
                  children: [
                    TextButton(
                      onPressed: _busy
                          ? null
                          : () => Navigator.of(context).pop(),
                      child: Text(managementText(context, 'Close')),
                    ),
                    FilledButton(
                      key: const Key('terminal-model-send'),
                      onPressed:
                          !_busy &&
                              state.canSwitch &&
                              hasChange &&
                              state.pending == null
                          ? _submit
                          : null,
                      child: Text(managementText(context, 'Send')),
                    ),
                  ],
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}
