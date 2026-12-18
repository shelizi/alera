import 'dart:async';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/automations/domain/mobile_automation.dart';
import 'package:alera_mobile/src/features/automations/infra/mobile_runtime_automation_repository.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:flutter/material.dart';

class const MobileAutomationCard({
  required final Future<MobileRuntimeClient> clientFuture,
  required final MobileAutomation automation,
  required final VoidCallback onChanged,
  required final VoidCallback onOpen,
  super.key,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Card(
      child: InkWell(
        onTap: onOpen,
        child: Padding(
          padding: AleraTokens.contentPadding,
          child: Column(
            crossAxisAlignment: .start,
            children: <Widget>[
              Row(
                children: <Widget>[
                  Expanded(
                    child: Text(
                      automation.name,
                      style: Theme.of(context).textTheme.titleMedium,
                    ),
                  ),
                  Chip(label: Text(_stateLabel(context, automation.state))),
                ],
              ),
              Text(automation.slug, style: AleraTokens.monoStyle),
              const SizedBox(height: AleraTokens.spaceSm),
              Text(
                automation.description.isEmpty
                    ? mobileText(context, 'No description.')
                    : automation.description,
              ),
              const SizedBox(height: AleraTokens.spaceMd),
              Wrap(
                spacing: AleraTokens.spaceSm,
                children: <Widget>[
                  FilledButton.icon(
                    onPressed: () => unawaited(_run(context)),
                    icon: const Icon(Icons.play_arrow),
                    label: const MobileText('Run Now'),
                  ),
                  if (automation.state == 'active')
                    OutlinedButton(
                      onPressed: () => unawaited(_pause(context)),
                      child: const MobileText('Pause'),
                    )
                  else if (automation.state == 'paused')
                    OutlinedButton(
                      onPressed: () => unawaited(_resume(context)),
                      child: const MobileText('Resume'),
                    ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }

  Future<void> _run(BuildContext context) async {
    final choice = await showDialog<(bool, String, bool, bool)>(
      context: context,
      builder: (_) => const MobileRunChoiceDialog(),
    );
    if (choice == null) return;
    try {
      await MobileRuntimeAutomationRepository(await clientFuture).runNow(
        automation.id,
        precheck: choice.$1,
        overlap: choice.$2,
        draftTest: choice.$3,
        revision: choice.$4 ? automation.revision : null,
      );
      onChanged();
    } on Object catch (error) {
      if (context.mounted) _showFailure(context, error);
    }
  }

  Future<void> _pause(BuildContext context) async {
    final choice = await showDialog<String>(
      context: context,
      builder: (_) => const MobilePauseChoiceDialog(),
    );
    if (choice == null) return;
    try {
      await MobileRuntimeAutomationRepository(await clientFuture)
          .pause(automation.id, activeRuns: choice);
      onChanged();
    } on Object catch (error) {
      if (context.mounted) _showFailure(context, error);
    }
  }

  Future<void> _resume(BuildContext context) async {
    try {
      await (await clientFuture).request('automation.resume', <String, Object?>{
        'id': automation.id,
      });
      onChanged();
    } on Object catch (error) {
      if (context.mounted) _showFailure(context, error);
    }
  }

  static void _showFailure(BuildContext context, Object error) {
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(
        content: MobileText(
          'Automation action failed: {details}',
          values: {'details': error.toString()},
        ),
        backgroundColor: Colors.red,
      ),
    );
  }

  static String _stateLabel(BuildContext context, String wireState) =>
      switch (wireState) {
        'draft' => mobileText(context, 'Draft'),
        'active' => mobileText(context, 'Active'),
        'paused' => mobileText(context, 'Paused'),
        'blocked' => mobileText(context, 'Blocked'),
        'trashed' => mobileText(context, 'Trashed'),
        _ => wireState,
      };
}

class const MobilePolicyDialog({
  required final Map<String, Object?> profile,
  required final Map<String, Object?> project,
  super.key,
}) extends StatefulWidget {
  @override
  State<MobilePolicyDialog> createState() => _MobilePolicyDialogState();
}

class _MobilePolicyDialogState extends State<MobilePolicyDialog> {
  late bool _activate;
  late bool _execute;
  late bool _restrictive;
  late bool _local;

  @override
  void initState() {
    super.initState();
    _activate = widget.profile['mayActivateOrEditActive'] == true;
    _execute = widget.profile['mayExecute'] == true;
    _restrictive = widget.project['restrictive'] == true;
    _local = widget.project['localApproved'] == true;
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const MobileText('Effective Automation Policy'),
    content: SingleChildScrollView(
      child: Column(
        mainAxisSize: .min,
        children: <Widget>[
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            title: const MobileText('May Activate Or Edit Active'),
            value: _activate,
            onChanged: (value) => setState(() => _activate = value),
          ),
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            title: const MobileText('May Execute'),
            value: _execute,
            onChanged: (value) => setState(() => _execute = value),
          ),
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            title: const MobileText('Restrictive Local Approval'),
            value: _restrictive,
            onChanged: (value) => setState(() => _restrictive = value),
          ),
          SwitchListTile(
            contentPadding: EdgeInsets.zero,
            title: const MobileText('Local Approval Granted'),
            value: _local,
            onChanged: (value) => setState(() => _local = value),
          ),
        ],
      ),
    ),
    actions: <Widget>[
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: const MobileText('Cancel'),
      ),
      FilledButton(
        onPressed: () => Navigator.pop(context, (
          activate: _activate,
          execute: _execute,
          restrictive: _restrictive,
          local: _local,
        )),
        child: const MobileText('Save Policy'),
      ),
    ],
  );
}

class const MobileRunChoiceDialog({super.key}) extends StatefulWidget {
  @override
  State<MobileRunChoiceDialog> createState() => _MobileRunChoiceDialogState();
}

class _MobileRunChoiceDialogState extends State<MobileRunChoiceDialog> {
  bool precheck = true;
  bool draft = false;
  bool exactRevision = false;
  String overlap = 'skip';

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const MobileText('Run Now'),
    scrollable: true,
    content: Column(
      mainAxisSize: .min,
      children: <Widget>[
        SwitchListTile.adaptive(
          title: const MobileText('Run Precheck'),
          value: precheck,
          onChanged: (value) => setState(() => precheck = value),
        ),
        SwitchListTile.adaptive(
          title: const MobileText('Audited Draft Test'),
          value: draft,
          onChanged: (value) => setState(() {
            draft = value;
            if (value) exactRevision = false;
          }),
        ),
        SwitchListTile.adaptive(
          title: const MobileText('Approve Exact Revision'),
          value: exactRevision,
          onChanged: (value) => setState(() {
            exactRevision = value;
            if (value) draft = false;
          }),
        ),
        DropdownButtonFormField<String>(
          initialValue: overlap,
          decoration: InputDecoration(
            labelText: mobileText(context, 'Overlap'),
          ),
          items: const <DropdownMenuItem<String>>[
            DropdownMenuItem(value: 'skip', child: MobileText('Skip')),
            DropdownMenuItem(value: 'queue', child: MobileText('Queue')),
            DropdownMenuItem(
              value: 'runLatestOnce',
              child: MobileText('Run Latest Once'),
            ),
            DropdownMenuItem(
              value: 'forceParallel',
              child: MobileText('Force Parallel'),
            ),
          ],
          onChanged: (value) => setState(() => overlap = value!),
        ),
      ],
    ),
    actions: <Widget>[
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: const MobileText('Cancel'),
      ),
      FilledButton(
        onPressed: () =>
            Navigator.pop(context, (precheck, overlap, draft, exactRevision)),
        child: const MobileText('Run'),
      ),
    ],
  );
}

class const MobilePauseChoiceDialog({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const MobileText('Pause Automation'),
    content: const MobileText('Choose what to do with active runs.'),
    actions: <Widget>[
      TextButton(
        onPressed: () => Navigator.pop(context, 'continue-active'),
        child: const MobileText('Continue Active'),
      ),
      FilledButton(
        onPressed: () => Navigator.pop(context, 'cancel-active'),
        child: const MobileText('Cancel Active'),
      ),
    ],
  );
}
