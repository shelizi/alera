// An extension of the State calls setState for it.
// ignore_for_file: invalid_use_of_protected_member

part of '../alera_management_ui.dart';

extension _PanelSettings on _ManagementAgentPanelState {
  Future<void> _loadPreferences() =>
      _settingsController.loadPreferences(loadAdapter: _loadAdapter);

  void _scheduleProbePoll() => _settingsController.scheduleProbePoll();

  void _loadAdapter() {
    final paths = managementJson(
      managementJson(_preferences!['preferences'])['adapterPaths'],
    );
    _adapter.text = paths[_prefProvider]?.toString() ?? '';
  }

  Future<void> _save() => _settingsController.save(
    adapterPath: _adapter.text,
    loadAdapter: _loadAdapter,
    closeSettings: () {
      if (mounted) setState(() => _settings = false);
    },
  );

  Widget _configuration() => ManagementChatSettings(
    controller: _settingsController,
    adapter: _adapter,
    busy: _busy,
    onProviderChanged: (id) => setState(() {
      _prefProvider = id;
      _loadAdapter();
    }),
    onAdapterEdited: () => setState(() {}),
    onProbe: (id) =>
        unawaited(_run(() => _settingsController.probeProvider(id))),
    onRefreshProbe: () =>
        unawaited(_run(_settingsController.refreshProviderSnapshot)),
    onRefresh: () => unawaited(_run(_loadPreferences)),
    onSave: () => unawaited(_run(_save)),
  );

  Future<void> _loadAgents() async {
    try {
      await _loadPreferences();
    } catch (_) {
      // The Agent of this chat is still listed.
    }
    if (mounted) setState(() => _agentsLoaded = true);
  }
}
