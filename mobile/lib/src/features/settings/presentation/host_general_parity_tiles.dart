import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:flutter/material.dart';
import 'package:logging/logging.dart';

/// Edits the Host's existing archive policy, not a phone-only timer.
class HostAutoArchiveTile extends StatelessWidget {
  const HostAutoArchiveTile({
    super.key,
    required this.days,
    required this.onChanged,
    this.enabled = true,
  });

  final int days;
  final ValueChanged<int> onChanged;
  final bool enabled;

  @override
  Widget build(BuildContext context) => ListTile(
    leading: const Icon(Icons.archive_outlined),
    title: const MobileText('Auto-Archive After Inactivity'),
    subtitle: Text(
      days == 0
          ? mobileText(context, 'Disabled')
          : mobileText(context, '{count} days', {'count': days}),
    ),
    trailing: const Icon(Icons.chevron_right),
    enabled: enabled,
    onTap: !enabled
        ? null
        : () async {
            final result = await showDialog<int>(
              context: context,
              builder: (_) => _ArchiveDaysDialog(days: days),
            );
            if (context.mounted && result != null && result != days) {
              onChanged(result);
            }
          },
  );
}

class _ArchiveDaysDialog extends StatefulWidget {
  const _ArchiveDaysDialog({required this.days});
  final int days;

  @override
  State<_ArchiveDaysDialog> createState() => _ArchiveDaysDialogState();
}

class _ArchiveDaysDialogState extends State<_ArchiveDaysDialog> {
  final _form = GlobalKey<FormState>();
  late final _input = TextEditingController(text: widget.days.toString());

  @override
  void dispose() {
    _input.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    title: const MobileText('Auto-Archive After Inactivity'),
    content: SingleChildScrollView(
      child: Form(
        key: _form,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const MobileText(
              'Days without activity before a workspace moves to Archived. Set 0 to disable automatic archiving.',
            ),
            const SizedBox(height: AleraTokens.space12),
            TextFormField(
              controller: _input,
              keyboardType: TextInputType.number,
              decoration: InputDecoration(
                labelText: mobileText(context, 'Days (0–365)'),
              ),
              validator: (value) {
                final days = int.tryParse(value?.trim() ?? '');
                return days == null || days < 0 || days > 365
                    ? mobileText(context, 'Enter a whole number from 0 to 365.')
                    : null;
              },
            ),
          ],
        ),
      ),
    ),
    actions: [
      TextButton(
        onPressed: () => Navigator.of(context).pop(),
        child: const MobileText('Cancel'),
      ),
      FilledButton(
        onPressed: () {
          if (_form.currentState!.validate()) {
            Navigator.of(context).pop(int.parse(_input.text.trim()));
          }
        },
        child: const MobileText('Save'),
      ),
    ],
  );
}

typedef _ProfileChoice = ({String? id});

/// Only select profile identities returned by the paired Host. A wrapped
/// nullable ID distinguishes choosing no default from dismissing the dialog.
class HostDefaultAgentProfileTile extends StatelessWidget {
  const HostDefaultAgentProfileTile({
    super.key,
    required this.profileId,
    required this.loadProfiles,
    required this.onChanged,
    this.enabled = true,
  });

  final String? profileId;
  final Future<List<AgentProfileSummary>> Function() loadProfiles;
  final ValueChanged<String?> onChanged;
  final bool enabled;

  Future<List<AgentProfileSummary>> _load() async {
    try {
      return await loadProfiles();
    } on Object catch (error, stack) {
      Logger('HostDefaultAgentProfileTile')
          .warning('Could not load Host Agent Profiles', error, stack);
      rethrow;
    }
  }

  @override
  Widget build(BuildContext context) => ListTile(
    leading: const Icon(Icons.smart_toy_outlined),
    title: const MobileText('Default Agent Profile'),
    subtitle: MobileText(
      profileId == null ? 'No default' : 'Configured on Host',
    ),
    trailing: const Icon(Icons.chevron_right),
    enabled: enabled,
    onTap: !enabled
        ? null
        : () async {
            final profiles = _load();
            final choice = await showDialog<_ProfileChoice>(
              context: context,
              builder: (_) => AlertDialog(
                title: const MobileText('Default Agent Profile'),
                content: SizedBox(
                  width: 320,
                  height: MediaQuery.sizeOf(context).height * 0.4,
                  child: FutureBuilder<List<AgentProfileSummary>>(
                    future: profiles,
                    builder: (context, snapshot) {
                      if (snapshot.hasError) {
                        return const Center(
                          child: MobileText(
                            'Could not load Agent Profiles. Close and retry.',
                          ),
                        );
                      }
                      if (!snapshot.hasData) {
                        return const Center(child: CircularProgressIndicator());
                      }
                      final items = snapshot.data!;
                      return ListView(
                        children: [
                          if (profileId != null &&
                              !items.any((item) => item.id == profileId))
                            const ListTile(
                              title: MobileText(
                                'Current default is no longer available.',
                              ),
                            ),
                          ListTile(
                            title: const MobileText('No default'),
                            selected: profileId == null,
                            onTap: () =>
                                Navigator.of(context)
                                    .pop<_ProfileChoice>((id: null)),
                          ),
                          for (final item in items)
                            ListTile(
                              title: Text(item.name),
                              subtitle: Text(item.agentType),
                              selected: profileId == item.id,
                              onTap: () =>
                                  Navigator.of(context)
                                      .pop<_ProfileChoice>((id: item.id)),
                            ),
                        ],
                      );
                    },
                  ),
                ),
                actions: [
                  TextButton(
                    onPressed: () => Navigator.of(context).pop(),
                    child: const MobileText('Cancel'),
                  ),
                ],
              ),
            );
            if (context.mounted && choice != null && choice.id != profileId) {
              onChanged(choice.id);
            }
          },
  );
}
