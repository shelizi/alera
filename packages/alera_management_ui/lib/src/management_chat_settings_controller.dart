import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/foundation.dart';

import 'management_native_problem.dart';

/// Owns management settings and bounded adapter probe polling for one panel.
final class ManagementChatSettingsController extends ChangeNotifier {
  ManagementChatSettingsController({
    required ManagementAgentClient client,
    required bool Function() alive,
    required bool Function() settingsOpen,
    required bool Function() mobile,
    required ManagementJson? Function() mobileAccess,
    required bool Function() canControl,
    required bool Function() panelBusy,
    required void Function(String? error) errorChanged,
  }) : _client = client,
       _alive = alive,
       _settingsOpen = settingsOpen,
       _mobile = mobile,
       _mobileAccess = mobileAccess,
       _canControl = canControl,
       _panelBusy = panelBusy,
       _errorChanged = errorChanged;

  ManagementAgentClient _client;
  final bool Function() _alive;
  final bool Function() _settingsOpen;
  final bool Function() _mobile;
  final ManagementJson? Function() _mobileAccess;
  final bool Function() _canControl;
  final bool Function() _panelBusy;
  final void Function(String? error) _errorChanged;

  ManagementJson? _preferences;
  List<ManagementJson> _providers = [];
  String? _prefProvider;
  bool _mcpEnabled = true;
  bool _mcpAutoApprove = true;
  String _mobileAccessLevel = 'disabled';
  bool _historySearchEnabled = true;
  Timer? _probeTimer;
  bool _probePolling = false;
  int _probePolls = 0;
  int _probeEpoch = 0;
  bool _disposed = false;

  ManagementAgentClient get client => _client;
  set client(ManagementAgentClient value) => _client = value;

  ManagementJson? get preferences => _preferences;
  List<ManagementJson> get providers => _providers;
  String? get prefProvider => _prefProvider;
  bool get mcpEnabled => _mcpEnabled;
  bool get mcpAutoApprove => _mcpAutoApprove;
  String get mobileAccessLevel => _mobileAccessLevel;
  bool get historySearchEnabled => _historySearchEnabled;

  set prefProvider(String? value) {
    if (_prefProvider == value) return;
    _prefProvider = value;
    _changed();
  }

  set mcpEnabled(bool value) {
    if (_mcpEnabled == value) return;
    _mcpEnabled = value;
    _changed();
  }

  set mcpAutoApprove(bool value) {
    if (_mcpAutoApprove == value) return;
    _mcpAutoApprove = value;
    _changed();
  }

  set mobileAccessLevel(String value) {
    if (_mobileAccessLevel == value) return;
    _mobileAccessLevel = value;
    _changed();
  }

  set historySearchEnabled(bool value) {
    if (_historySearchEnabled == value) return;
    _historySearchEnabled = value;
    _changed();
  }

  bool get hasCheckingProbe => _providers.any(
    (p) =>
        p['probe'] is Map && managementJson(p['probe'])['status'] == 'checking',
  );

  bool get hasUnansweredProgram =>
      _providers.any(ManagementNativeProblem.passing);

  void _changed() {
    if (!_disposed) notifyListeners();
  }

  /// Invalidates probe answers that belong to another settings generation.
  void invalidateProbePolling() {
    _probeEpoch++;
    _probeTimer?.cancel();
  }

  void scheduleProbePoll() {
    _probeTimer?.cancel();
    if (!_alive() ||
        !_settingsOpen() ||
        _mobile() ||
        !_canControl() ||
        !(hasCheckingProbe || hasUnansweredProgram) ||
        _probePolls >= 30) {
      return;
    }
    _probeTimer = Timer(
      Duration(seconds: hasCheckingProbe ? 2 : 10),
      () => unawaited(pollProbe()),
    );
  }

  Future<void> updateProviderSnapshot() async {
    final epoch = _probeEpoch;
    final revision = _preferences?['revision'];
    final result = await _client.providerSnapshot();
    if (!_alive() ||
        !_settingsOpen() ||
        !_canControl() ||
        epoch != _probeEpoch ||
        _preferences?['revision'] != revision) {
      return;
    }
    if (result['preferencesRevision'] != null &&
        result['preferencesRevision'] != revision) {
      _providers = [
        for (final p in _providers)
          {
            ...p,
            'probe': {'status': 'notTested', 'handshakeVerified': false},
            'handshakeVerified': false,
          },
      ];
      _preferences = null;
      _errorChanged(
        'Saved adapter settings changed. Refresh adapters before testing.',
      );
      _changed();
      return;
    }
    _providers = managementItems(result['items']);
    _changed();
  }

  Future<void> pollProbe() async {
    if (!_alive() ||
        !_settingsOpen() ||
        _mobile() ||
        !_canControl() ||
        !(hasCheckingProbe || hasUnansweredProgram)) {
      return;
    }
    if (_panelBusy() || _probePolling) {
      scheduleProbePoll();
      return;
    }
    _probePolling = true;
    _probePolls++;
    try {
      await updateProviderSnapshot();
    } catch (_) {
      /* Manual refresh remains available after a bounded retry. */
    } finally {
      _probePolling = false;
      scheduleProbePoll();
    }
  }

  /// Reads preferences and providers. [loadAdapter] copies the saved path of
  /// the selected provider into its text field, which stays owned by the UI.
  Future<void> loadPreferences({required void Function() loadAdapter}) async {
    if (_mobile()) {
      final access = _mobileAccess()!;
      if (!_canControl()) return;
      final providers = (access['providers'] as List? ?? const [])
          .whereType<String>()
          .map((p) => <String, Object?>{'provider': p})
          .toList();
      _preferences = {
        'preferences': {
          'defaultProvider': access['defaultProvider'],
          'mcpEnabled': access['mcpEnabled'],
          'adapterPaths': <String, Object?>{},
        },
      };
      _providers = providers;
      _prefProvider = access['defaultProvider'] as String?;
      _mcpEnabled = access['mcpEnabled'] == true;
      _changed();
      return;
    }
    final prefs = await _client.preferences();
    final snapshot = await _client.providerSnapshot();
    final providers = managementItems(snapshot['items']);
    if (!_alive() || !_canControl()) return;
    if (snapshot['preferencesRevision'] != null &&
        snapshot['preferencesRevision'] != prefs['revision']) {
      throw StateError('Adapter settings changed during discovery.');
    }
    final values = managementJson(prefs['preferences']);
    _preferences = prefs;
    _providers = providers;
    _prefProvider = values['defaultProvider'] as String?;
    _mcpEnabled = values['mcpEnabled'] == true;
    _mcpAutoApprove = values['mcpAutoApprove'] != false;
    _mobileAccessLevel = values['mobileAccess'] as String? ?? 'disabled';
    _historySearchEnabled = values['historySearchEnabled'] != false;
    loadAdapter();
    _changed();
    _probeEpoch++;
    _probePolls = 0;
    scheduleProbePoll();
  }

  /// Tests the saved adapter of [id]; no conversation or prompt is started.
  Future<void> probeProvider(String id) async {
    final result = await _client.probeProvider(
      id,
      _preferences!['revision'] as int,
    );
    if (!_alive()) return;
    _providers = [
      for (final p in _providers)
        if (p['provider'] == id)
          {...p, 'probe': result, 'handshakeVerified': false}
        else
          p,
    ];
    _probePolls = 0;
    _changed();
    scheduleProbePoll();
  }

  Future<void> refreshProviderSnapshot() async {
    await updateProviderSnapshot();
    _probePolls = 0;
    scheduleProbePoll();
  }

  /// Saves the settings and reads back the revision the Host accepted.
  Future<void> save({
    required String adapterPath,
    required void Function() loadAdapter,
    required void Function() closeSettings,
  }) async {
    if (_mobile() || !_canControl()) return;
    final saved = _preferences;
    if (saved == null) return;
    final values = managementJson(saved['preferences']);
    final paths = managementJson(values['adapterPaths']);
    if (_prefProvider != null) {
      final path = adapterPath.trim();
      if (path.isEmpty) {
        paths.remove(_prefProvider);
      } else {
        paths[_prefProvider!] = path;
      }
    }
    await _client.savePreferences(saved['revision'] as int, {
      'defaultProvider': _prefProvider,
      'mcpEnabled': _mcpEnabled,
      'mcpAutoApprove': _mcpAutoApprove,
      'adapterPaths': paths,
      'mobileAccess': _mobileAccessLevel,
      'historySearchEnabled': _historySearchEnabled,
    });
    await loadPreferences(loadAdapter: loadAdapter);
    if (_alive()) closeSettings();
  }

  @override
  void dispose() {
    invalidateProbePolling();
    _disposed = true;
    super.dispose();
  }
}
