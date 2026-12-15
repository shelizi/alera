import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';

import 'dart:convert';

import 'package:alera_configuration/alera_configuration.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:flutter/material.dart';

class const AleraConfigurationReview({
  super.key,
  required final String target,
  required final ConfigurationScreenState state,
  required this.onRefresh,
  required this.onHistory,
  required final ValueChanged<int> onRestore,
  required final void Function(ConfigurationDifference, ConfigurationChoice)
  onChoice,
  required final void Function(ConfigurationDifference, String) onRename,
  required final ValueChanged<ConfigurationChoice> onChooseAll,
  required final ValueChanged<bool> onApply,
  required this.onRetry,
}) extends StatelessWidget {
  final VoidCallback onRefresh, onHistory, onRetry;

  @override
  Widget build(BuildContext context) {
    final review = state.review;
    final differences = review?.merge.differences ?? [];
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        MobileText(
          'Target: {target}',
          values: {'target': target},
          style: Theme.of(context).textTheme.titleMedium,
        ),
        const SizedBox(height: AleraTokens.space12),
        const MobileText(
          'Configuration is stored in your Alera account and can be read by the service. Review custom commands and prompts for embedded secrets. Credentials and device permissions stay local.',
        ),
        const SizedBox(height: AleraTokens.space12),
        Wrap(
          spacing: AleraTokens.space8,
          runSpacing: AleraTokens.space8,
          children: [
            OutlinedButton(
              onPressed: state.busy ? null : onRefresh,
              child: const MobileText('Review Changes'),
            ),
            OutlinedButton(
              onPressed: state.busy ? null : onHistory,
              child: const MobileText('History'),
            ),
            if (review?.local.pending != null)
              OutlinedButton(
                onPressed: state.busy ? null : onRetry,
                child: const MobileText('Retry Pending Upload'),
              ),
          ],
        ),
        if (state.busy) const LinearProgressIndicator(),
        if (state.error != null)
          Padding(
            padding: const EdgeInsets.symmetric(vertical: AleraTokens.space12),
            child: SelectableText(
              state.error!,
              style: TextStyle(color: Theme.of(context).colorScheme.error),
            ),
          ),
        if (review != null) ...[
          const SizedBox(height: AleraTokens.space12),
          Text(
            mobileText(
              context,
              'Shared version: {version} • Comparing: {source}',
              {
                'version': review.head?.revision ?? mobileText(context, 'None'),
                'source':
                    review.source?.revision ?? mobileText(context, 'Empty'),
              },
            ),
          ),
          Text(
            mobileText(
              context,
              '{count} differences • {unresolved} unresolved',
              {
                'count': differences.length,
                'unresolved': differences.where((d) => d.choice == null).length,
              },
            ),
          ),
          Wrap(
            spacing: AleraTokens.space8,
            children: [
              TextButton(
                onPressed: state.busy ? null : () => onChooseAll(.local),
                child: const MobileText('Keep All Local'),
              ),
              TextButton(
                onPressed: state.busy ? null : () => onChooseAll(.remote),
                child: const MobileText('Keep All Remote'),
              ),
            ],
          ),
          for (final difference in differences)
            Padding(
              padding: const EdgeInsets.only(bottom: AleraTokens.space12),
              child: Card(
                child: Padding(
                  padding: const EdgeInsets.all(AleraTokens.space12),
                  child: Column(
                    crossAxisAlignment: .stretch,
                    children: [
                      Text(
                        difference.label,
                        style: Theme.of(context).textTheme.titleSmall,
                      ),
                      if (difference.conflict)
                        const MobileText(
                          'Both sides changed this value. Choose what to keep.',
                        ),
                      const SizedBox(height: AleraTokens.space8),
                      SelectableText(
                        mobileText(context, 'Local: {value}', {
                          'value': _display(context, difference, true),
                        }),
                      ),
                      const SizedBox(height: AleraTokens.space8),
                      SelectableText(
                        mobileText(context, 'Remote: {value}', {
                          'value': _display(context, difference, false),
                        }),
                      ),
                      DropdownButton<ConfigurationChoice>(
                        isExpanded: true,
                        value: difference.choice,
                        hint: const MobileText('Choose A Value'),
                        items: const [
                          DropdownMenuItem(
                            value: .local,
                            child: MobileText('Keep Local'),
                          ),
                          DropdownMenuItem(
                            value: .remote,
                            child: MobileText('Keep Remote'),
                          ),
                        ],
                        onChanged: state.busy
                            ? null
                            : (value) {
                                if (value != null) onChoice(difference, value);
                              },
                      ),
                      if (difference.choice != null && difference.canRename)
                        TextFormField(
                          key: ValueKey(
                            '${difference.label}/${difference.choice}',
                          ),
                          initialValue:
                              (difference.path.last == 'name'
                                      ? difference.result
                                      : jsonMap(difference.result)['name'])
                                  as String?,
                          decoration: InputDecoration(
                            labelText: mobileText(
                              context,
                              difference.path.contains('textActions')
                                  ? 'Action Name'
                                  : 'Profile Name',
                            ),
                          ),
                          onChanged: state.busy
                              ? null
                              : (value) => onRename(difference, value),
                        ),
                      SelectableText(
                        mobileText(context, 'Result: {value}', {
                          'value': difference.choice == null
                              ? mobileText(context, 'Unresolved')
                              : difference.customResult != null
                              ? const JsonEncoder.withIndent('  ')
                                    .convert(difference.result)
                              : _display(
                                  context,
                                  difference,
                                  difference.choice ==
                                      ConfigurationChoice.local,
                                ),
                        }),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          MobileText(
            'These changes apply only to {target}.',
            values: {'target': target},
          ),
          const SizedBox(height: AleraTokens.space8),
          Wrap(
            spacing: AleraTokens.space8,
            runSpacing: AleraTokens.space8,
            children: [
              FilledButton(
                onPressed: state.busy || review.merge.hasUnresolved
                    ? null
                    : () => onApply(false),
                child: const MobileText('Apply To Device'),
              ),
              FilledButton(
                onPressed: state.busy || review.merge.hasUnresolved
                    ? null
                    : () => onApply(true),
                child: const MobileText('Apply And Upload'),
              ),
            ],
          ),
          const SizedBox(height: AleraTokens.space12),
          const MobileText(
            'Leaving this screen without applying keeps your configuration unchanged. If upload fails after applying, local changes remain pending.',
          ),
        ],
        for (final item in state.history)
          ListTile(
            title: MobileText(
              'Version {revision} • {device}',
              values: {
                'revision': item['revision'],
                'device': item['deviceName'],
              },
            ),
            subtitle: Text('${item['createdAt']}\n${item['summary']}'),
            trailing: TextButton(
              onPressed: state.busy
                  ? null
                  : () => onRestore(item['revision'] as int),
              child: const MobileText('Compare'),
            ),
          ),
      ],
    );
  }

  String _display(
    BuildContext context,
    ConfigurationDifference difference,
    bool local,
  ) {
    if (local ? difference.localAbsent : difference.remoteAbsent) {
      return mobileText(context, '(Removed)');
    }
    return const JsonEncoder.withIndent('  ')
        .convert(local ? difference.local : difference.remote);
  }
}
