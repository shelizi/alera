import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/chips/alera_chip.dart';
import 'package:alera/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera/src/design_system/forms/alera_setting_row.dart';
import 'package:alera/src/design_system/forms/alera_text_field.dart';
import 'package:alera/src/design_system/icons/alera_icons.dart';
import 'package:alera/src/design_system/layout/alera_confirm_dialog.dart';
import 'package:alera/src/design_system/layout/alera_settings_group.dart';
import 'package:alera/src/features/account/application/alera_account_providers.dart';
import 'package:alera/src/features/account/domain/alera_account_status.dart';
import 'package:alera/src/features/account/presentation/account_admin_group.dart';
import 'package:alera/src/features/account/presentation/account_devices_group.dart';
import 'package:alera/src/features/settings/presentation/rows/settings_rows.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class const AccountSettingsPane({
  super.key,
  final Map<String, GlobalKey> groupKeys = const <String, GlobalKey>{},
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<AccountSettingsPane> createState() =>
      _AccountSettingsPaneState();
}

class _AccountSettingsPaneState extends ConsumerState<AccountSettingsPane> {
  final TextEditingController _transferTargetController =
      TextEditingController();

  @override
  void dispose() {
    _transferTargetController.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    ref.listen(aleraAccountSignInFailureProvider, (_, next) {
      next.whenData((message) => _showError('Sign in failed: $message'));
    });
    ref.listen(aleraAccountActionsProvider, (_, next) {
      if (next case AsyncError(:final error)) {
        _showError(_cleanError(error));
      }
    });

    final status = ref.watch(aleraAccountStatusProvider);
    final busy = ref.watch(aleraAccountActionsProvider).isLoading;
    return status.when(
      loading: () => const Center(child: CircularProgressIndicator()),
      error: (error, _) => AleraEmptyState(
        icon: AleraIcons.account,
        title: context.tr('Account unavailable'),
        message: _cleanError(error),
      ),
      data: (value) => SingleChildScrollView(
        child: Column(
          crossAxisAlignment: .stretch,
          children: <Widget>[
            if (value.privateCloud case final cloud?) ...<Widget>[
              KeyedSubtree(
                key: widget.groupKeys['privateCloud'],
                child: _privateCloudGroup(cloud, busy),
              ),
              const SizedBox(height: AleraTokens.space16),
            ],
            KeyedSubtree(
              key: widget.groupKeys['identity'],
              child: _identityGroup(value, busy),
            ),
            if (value.connected &&
                (value.privateCloud?.enabled ?? false)) ...<Widget>[
              const SizedBox(height: AleraTokens.space16),
              KeyedSubtree(
                key: widget.groupKeys['devices'],
                child: const AccountDevicesGroup(),
              ),
              AccountAdminGroup(key: ValueKey(value.account?.email)),
            ],
            const SizedBox(height: AleraTokens.space16),
            KeyedSubtree(
              key: widget.groupKeys['push'],
              child: _pushGroup(value, busy),
            ),
            const SizedBox(height: AleraTokens.space16),
            KeyedSubtree(
              key: widget.groupKeys['ownership'],
              child: _ownershipGroup(value, busy),
            ),
          ],
        ),
      ),
    );
  }

  Widget _identityGroup(AleraAccountStatus status, bool busy) {
    final account = status.account;
    final cloud = status.privateCloud;
    final unavailable =
        busy || (cloud != null && (!cloud.enabled || cloud.operationPending));
    return AleraSettingsGroup(
      title: 'Identity',
      description: 'Your Alera identity protects cloud delivery and stays optional for local features.',
      children: <Widget>[
        if (account == null) ...<Widget>[
          if (cloud != null)
            SettingsButtonRow(
              title: 'Local Account',
              description: 'Sign in with an account created by your private server administrator. No Google or GitHub required.',
              buttonLabel: 'Sign In',
              onPressed: unavailable ? null : () => _signInLocal(cloud),
            ),
          SettingsButtonRow(
            title: 'Continue With Google',
            description: 'Sign in through your default browser.',
            buttonLabel: 'Google',
            onPressed: unavailable ? null : () => _actions.signIn(.google),
          ),
          SettingsButtonRow(
            title: 'Continue With GitHub',
            description: 'Uses profile and verified email access only. Repository access is never requested.',
            buttonLabel: 'GitHub',
            onPressed: unavailable ? null : () => _actions.signIn(.github),
          ),
        ] else ...<Widget>[
          AleraSettingRow(
            title: 'Alera Account',
            description: 'Runtime ${account.runtimeId}',
            controlWidth: 280,
            child: Column(
              crossAxisAlignment: .end,
              children: <Widget>[
                Text(
                  account.email,
                  maxLines: 1,
                  overflow: .ellipsis,
                  style: Theme.of(context).textTheme.bodyMedium,
                ),
                const SizedBox(height: AleraTokens.space6),
                Wrap(
                  spacing: AleraTokens.space4,
                  runSpacing: AleraTokens.space4,
                  alignment: .end,
                  children: <Widget>[
                    for (final provider in account.providers)
                      AleraChip(label: provider.label),
                  ],
                ),
              ],
            ),
          ),
          for (final provider in AleraIdentityProvider.values)
            if (cloud == null && !account.providers.contains(provider))
              SettingsButtonRow(
                title: 'Link ${provider.label}',
                description:
                    'Add another verified sign-in method to this account.',
                buttonLabel: 'Link',
                onPressed: busy ? null : () => _actions.link(provider),
              ),
          SettingsButtonRow(
            title: 'Sign Out',
            description: 'Stops remote access to this desktop. After signing in again, another approved desktop must approve it.',
            buttonLabel: 'Sign Out',
            onPressed: unavailable ? null : _actions.signOut,
          ),
        ],
        if (status.signInPending)
          SettingsButtonRow(
            title: 'Browser Sign In',
            description: 'A provider authorization is waiting in your browser.',
            buttonLabel: 'Cancel',
            onPressed: busy ? null : _actions.cancelSignIn,
          ),
      ],
    );
  }

  Widget _pushGroup(AleraAccountStatus status, bool busy) {
    if (status.privateCloud != null) {
      return const AleraSettingsGroup(
        title: 'Mobile Push',
        description: 'Push delivery is unavailable on the private server.',
        children: <Widget>[],
      );
    }
    final enabled = status.connected && !busy;
    final preferences = status.push;
    final subscriptionCount = status.account?.pushSubscriptionCount ?? 0;
    return AleraSettingsGroup(
      title: 'Mobile Push',
      description: 'Notifications are delivered only to mobile devices enrolled in this account.',
      children: <Widget>[
        _switchRow(
          title: 'Enable Mobile Push',
          description: status.connected
              ? '$subscriptionCount active mobile subscription(s).'
              : 'Sign in before enabling cloud delivery.',
          value: preferences.enabled,
          enabled: enabled,
          onChanged: (value) =>
              _updatePush(preferences.copyWith(enabled: value)),
        ),
        _switchRow(
          title: 'Attention Required',
          description: 'Notify for waiting or blocked agents, decision gates, and escalations.',
          value: preferences.attention,
          enabled: enabled,
          onChanged: (value) =>
              _updatePush(preferences.copyWith(attention: value)),
        ),
        _switchRow(
          title: 'Agent Finished',
          description: 'Notify when an agent finishes a turn.',
          value: preferences.done,
          enabled: enabled,
          onChanged: (value) => _updatePush(preferences.copyWith(done: value)),
        ),
        _switchRow(
          title: 'Terminal Ended',
          description: 'Notify when a terminal session exits or is closed.',
          value: preferences.terminalExit,
          enabled: enabled,
          onChanged: (value) =>
              _updatePush(preferences.copyWith(terminalExit: value)),
        ),
      ],
    );
  }

  Widget _ownershipGroup(AleraAccountStatus status, bool busy) {
    if (status.privateCloud != null) {
      return const AleraSettingsGroup(
        title: 'Ownership',
        description: 'The server administrator manages accounts. Manage your devices under Devices.',
        children: <Widget>[],
      );
    }
    final connected = status.connected;
    return AleraSettingsGroup(
      title: 'Ownership',
      description:
          'Move this runtime to another account or remove your cloud identity.',
      children: <Widget>[
        AleraSettingRow(
          title: 'Target Account ID',
          description: 'Moving a runtime signs this installation out and requires authentication again.',
          child: AleraTextField(
            controller: _transferTargetController,
            hintText: 'Account ID',
            enabled: connected && !busy,
            onChanged: (_) => setState(() {}),
          ),
        ),
        SettingsButtonRow(
          title: 'Move This Runtime',
          description:
              'Transfer runtime ownership and its mobile subscriptions.',
          buttonLabel: 'Move Runtime',
          onPressed:
              connected &&
                  !busy &&
                  _transferTargetController.text.trim().isNotEmpty
              ? _confirmTransfer
              : null,
        ),
        SettingsButtonRow(
          title: 'Delete Alera Account',
          description: 'Permanently removes provider identities, cloud sessions, subscriptions, and quota records.',
          buttonLabel: 'Delete Account',
          onPressed: connected && !busy ? _confirmDelete : null,
        ),
      ],
    );
  }

  Widget _privateCloudGroup(PrivateCloudStatus cloud, bool busy) {
    return AleraSettingsGroup(
      title: 'Private Cloud',
      description: 'Only your explicitly approved server may connect. An approved mobile device has full remote control.',
      children: <Widget>[
        SettingsButtonRow(
          title: 'Server URL',
          description: cloud.restartRequired
              ? 'Active: ${cloud.activeOrigin}\nNext start: ${cloud.nextStartOrigin}'
              : cloud.activeOrigin,
          buttonLabel: 'Edit',
          onPressed: busy || cloud.operationPending
              ? null
              : () => _editPrivateOrigin(cloud),
        ),
        if (cloud.environmentOverride)
          const Text('ALERA_CLOUD_URL overrides the saved server.'),
        if (cloud.restartRequired)
          const Text(
            'Restart the Runtime Host to apply the saved server before enabling.',
          ),
        _switchRow(
          title: 'Enable Private Relay',
          description: _relayDescription(cloud),
          value: cloud.enabled,
          enabled:
              !busy &&
              (cloud.enabled || (cloud.canEnable && !cloud.operationPending)),
          onChanged: (enabled) => _togglePrivateCloud(cloud, enabled),
        ),
        if (cloud.enabled)
          SettingsButtonRow(
            title: 'Reconnect',
            description: 'Connect to the private server again.',
            buttonLabel: 'Reconnect',
            onPressed: busy || cloud.operationPending
                ? null
                : () =>
                      _actions.setPrivateCloudEnabled(cloud.activeOrigin, true),
          ),
      ],
    );
  }

  String _relayDescription(PrivateCloudStatus cloud) {
    final state = context.tr(switch (cloud.relayState) {
      'connected' => 'Connected to the encrypted relay.',
      'connecting' => 'Connecting to the relay.',
      'retrying' => 'The relay is unavailable. Reconnecting automatically.',
      'sign_in_required' => 'Sign in to your Alera account to connect.',
      _ => 'The relay is not connected.',
    });
    final reason = cloud.relayState == 'connected' ? null : cloud.relayError;
    return reason == null ? state : '$state $reason';
  }

  Future<void> _signInLocal(PrivateCloudStatus cloud) async {
    final credentials = await showDialog<(String, String)>(
      context: context,
      builder: (_) => _LocalAccountLoginDialog(origin: cloud.activeOrigin),
    );
    if (credentials == null || !mounted) return;
    await _actions.signInLocal(
      expectedOrigin: cloud.activeOrigin,
      login: credentials.$1,
      password: credentials.$2,
    );
  }

  Future<void> _editPrivateOrigin(PrivateCloudStatus cloud) async {
    final controller = TextEditingController(text: cloud.nextStartOrigin);
    final value = await showDialog<(String, bool)>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: const Text('Private Cloud Server'),
        content: TextField(
          controller: controller,
          autofocus: true,
          decoration: const InputDecoration(
            labelText: 'HTTPS server URL',
            helperText: 'Leave blank to restore the disabled default.',
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: Text(dialogContext.tr('Cancel')),
          ),
          if (cloud.enabled) ...[
            TextButton(
              onPressed: () =>
                  Navigator.of(dialogContext)
                      .pop((controller.text.trim(), false)),
              child: Text(dialogContext.tr('Save')),
            ),
            // Enabling another server is agreed to here, never carried over.
            FilledButton(
              onPressed: () =>
                  Navigator.of(dialogContext)
                      .pop((controller.text.trim(), true)),
              child: Text(dialogContext.tr('Save And Connect')),
            ),
          ] else
            FilledButton(
              onPressed: () =>
                  Navigator.of(dialogContext)
                      .pop((controller.text.trim(), false)),
              child: Text(dialogContext.tr('Save')),
            ),
        ],
      ),
    );
    controller.dispose();
    if (value != null && mounted) {
      final (origin, connect) = value;
      await _actions.setPrivateCloudOrigin(
        origin.isEmpty ? null : origin,
        connect: connect,
      );
    }
  }

  Future<void> _togglePrivateCloud(
    PrivateCloudStatus cloud,
    bool enabled,
  ) async {
    if (enabled) {
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (_) => AleraConfirmDialog(
          title: 'Enable Private Relay',
          message:
              'Connect to ${cloud.activeOrigin}? Approved mobile devices can control this runtime. Only enable a server you trust.',
          confirmLabel: 'Enable',
        ),
      );
      if (confirmed != true || !mounted) return;
    }
    await _actions.setPrivateCloudEnabled(cloud.activeOrigin, enabled);
  }

  AleraSettingRow _switchRow({
    required String title,
    required String description,
    required bool value,
    required bool enabled,
    required ValueChanged<bool> onChanged,
  }) {
    return AleraSettingRow(
      title: title,
      description: description,
      child: Align(
        alignment: Alignment.centerRight,
        child: Switch(value: value, onChanged: enabled ? onChanged : null),
      ),
    );
  }

  AleraAccountActions get _actions =>
      ref.read(aleraAccountActionsProvider.notifier);

  Future<void> _updatePush(MobilePushPreferences preferences) {
    return _actions.updatePush(preferences);
  }

  Future<void> _confirmTransfer() async {
    final target = _transferTargetController.text.trim();
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => AleraConfirmDialog(
        title: 'Move This Runtime',
        message:
            'Transfer this runtime and its mobile subscriptions to account $target? This installation will sign out.',
        confirmLabel: 'Move Runtime',
        destructive: true,
      ),
    );
    if (confirmed == true && mounted) {
      await _actions.transferRuntime(target);
    }
  }

  Future<void> _confirmDelete() async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (_) => const AleraConfirmDialog(
        title: 'Delete Alera Account',
        message: 'This permanently removes your Alera cloud identity, active sessions, mobile subscriptions, and quota records. Recent sign-in may be required.',
        confirmLabel: 'Delete Account',
        destructive: true,
      ),
    );
    if (confirmed == true && mounted) {
      await _actions.deleteAccount();
    }
  }

  void _showError(String message) {
    if (!mounted) {
      return;
    }
    ScaffoldMessenger.of(context)
        .showSnackBar(SnackBar(content: Text(context.tr(message))));
  }
}

// Keep password editing state inside a short-lived dialog only.
class _LocalAccountLoginDialog extends StatefulWidget {
  const _LocalAccountLoginDialog({required this.origin});

  final String origin;

  @override
  State<_LocalAccountLoginDialog> createState() =>
      _LocalAccountLoginDialogState();
}

class _LocalAccountLoginDialogState extends State<_LocalAccountLoginDialog> {
  final _login = TextEditingController();
  final _password = TextEditingController();

  bool get _valid =>
      _login.text.trim().contains('@') && _password.text.runes.length >= 12;

  @override
  void dispose() {
    _password.clear();
    _password.dispose();
    _login.dispose();
    super.dispose();
  }

  void _submit() {
    if (!_valid) return;
    final value = (_login.text.trim(), _password.text);
    _password.clear();
    Navigator.of(context).pop(value);
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Private Cloud Sign In'),
      content: SizedBox(
        width: 360,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Text(widget.origin),
            const SizedBox(height: 12),
            TextField(
              controller: _login,
              autofocus: true,
              keyboardType: TextInputType.emailAddress,
              textInputAction: TextInputAction.next,
              autocorrect: false,
              enableSuggestions: false,
              decoration: const InputDecoration(labelText: 'Email'),
              onChanged: (_) => setState(() {}),
            ),
            const SizedBox(height: 12),
            TextField(
              controller: _password,
              obscureText: true,
              autocorrect: false,
              enableSuggestions: false,
              textInputAction: TextInputAction.done,
              decoration: const InputDecoration(labelText: 'Password'),
              onChanged: (_) => setState(() {}),
              onSubmitted: (_) => _submit(),
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: _valid ? _submit : null,
          child: const Text('Sign In'),
        ),
      ],
    );
  }
}

String _cleanError(Object error) {
  return error.toString().replaceFirst(
    RegExp(r'^(StateError|Exception):\s*'),
    '',
  );
}
