import 'package:alera_management/alera_management.dart';
import 'package:alera_management_ui/src/management_chat_settings_controller.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  ManagementChatSettingsController controller({
    required ManagementAgentClient client,
    bool Function()? settingsOpen,
    bool Function()? mobile,
    ManagementJson? Function()? mobileAccess,
    bool Function()? canControl,
    bool Function()? panelBusy,
    void Function(String? error)? errorChanged,
    void Function()? onChanged,
  }) {
    var alive = true;
    final controller = ManagementChatSettingsController(
      client: client,
      alive: () => alive,
      settingsOpen: settingsOpen ?? () => false,
      mobile: mobile ?? () => false,
      mobileAccess: mobileAccess ?? () => null,
      canControl: canControl ?? () => true,
      panelBusy: panelBusy ?? () => false,
      errorChanged: errorChanged ?? (_) {},
    );
    if (onChanged != null) controller.addListener(onChanged);
    addTearDown(() {
      alive = false;
      controller.dispose();
    });
    return controller;
  }

  ManagementAgentClient client({
    int revision = 7,
    Object? preferencesRevision = 7,
    List<ManagementJson> providers = const [
      {'provider': 'codex', 'available': true},
    ],
    void Function(ManagementJson payload)? saved,
  }) => ManagementAgentClient((method, payload, _) async {
    switch (method) {
      case 'managementAgent.preferences':
        return {
          'revision': revision,
          'preferences': {
            'defaultProvider': 'codex',
            'mcpEnabled': true,
            'mcpAutoApprove': false,
            'mobileAccess': 'review',
            'historySearchEnabled': false,
            'adapterPaths': {'codex': '/saved/acp'},
          },
        };
      case 'managementAgent.providers':
        return {'preferencesRevision': preferencesRevision, 'items': providers};
      case 'managementAgent.setPreferences':
        saved?.call(payload);
        return {'accepted': true};
      default:
        throw StateError('Unexpected request: $method');
    }
  });

  test(
    'loads desktop settings and providers without changing the UI field owner',
    () async {
      var adapterLoads = 0;
      var notifications = 0;
      final settings = controller(
        client: client(),
        onChanged: () => notifications++,
      );

      await settings.loadPreferences(loadAdapter: () => adapterLoads++);

      expect(settings.preferences?['revision'], 7);
      expect(settings.providers.single['provider'], 'codex');
      expect(settings.prefProvider, 'codex');
      expect(settings.mcpEnabled, isTrue);
      expect(settings.mcpAutoApprove, isFalse);
      expect(settings.mobileAccessLevel, 'review');
      expect(settings.historySearchEnabled, isFalse);
      expect(adapterLoads, 1);
      expect(notifications, 1);
    },
  );

  test(
    'loads remote settings from the mobile policy without probing',
    () async {
      final settings = controller(
        client: client(),
        mobile: () => true,
        mobileAccess: () => {
          'providers': ['claude', 'codex'],
          'defaultProvider': 'claude',
          'mcpEnabled': false,
        },
      );
      var adapterLoads = 0;

      await settings.loadPreferences(loadAdapter: () => adapterLoads++);

      expect(settings.providers.map((p) => p['provider']), ['claude', 'codex']);
      expect(settings.prefProvider, 'claude');
      expect(settings.mcpEnabled, isFalse);
      expect(adapterLoads, 0);
    },
  );

  test(
    'a changed settings revision invalidates the saved test result',
    () async {
      String? error;
      var snapshotRevision = 7;
      final api = ManagementAgentClient((method, payload, _) async {
        if (method == 'managementAgent.preferences') {
          return client().preferences();
        }
        if (method == 'managementAgent.providers') {
          return {
            'preferencesRevision': snapshotRevision,
            'items': [
              {'provider': 'codex', 'available': true},
            ],
          };
        }
        throw StateError('Unexpected request: $method');
      });
      final settings = controller(
        client: api,
        settingsOpen: () => true,
        errorChanged: (value) => error = value,
      );
      await settings.loadPreferences(loadAdapter: () {});
      snapshotRevision = 8;

      await settings.updateProviderSnapshot();

      expect(settings.preferences, isNull);
      expect(settings.providers.single['probe'], {
        'status': 'notTested',
        'handshakeVerified': false,
      });
      expect(
        error,
        'Saved adapter settings changed. Refresh adapters before testing.',
      );
    },
  );

  test('saves the trimmed adapter path with the current revision', () async {
    ManagementJson? saved;
    var closed = false;
    var adapterLoads = 0;
    final settings = controller(
      client: client(saved: (payload) => saved = payload),
    );
    await settings.loadPreferences(loadAdapter: () => adapterLoads++);
    settings
      ..prefProvider = 'claude'
      ..mcpEnabled = false
      ..mcpAutoApprove = true
      ..mobileAccessLevel = 'control'
      ..historySearchEnabled = true;

    await settings.save(
      adapterPath: '  /tmp/claude-acp  ',
      loadAdapter: () => adapterLoads++,
      closeSettings: () => closed = true,
    );

    expect(saved, {
      'expectedRevision': 7,
      'preferences': {
        'defaultProvider': 'claude',
        'mcpEnabled': false,
        'mcpAutoApprove': true,
        'adapterPaths': {'codex': '/saved/acp', 'claude': '/tmp/claude-acp'},
        'mobileAccess': 'control',
        'historySearchEnabled': true,
      },
    });
    expect(adapterLoads, 2);
    expect(closed, isTrue);
  });

  test('updates only the probed provider with the saved revision', () async {
    var requested = <ManagementJson>[];
    final fallback = client();
    final api = ManagementAgentClient((method, payload, _) async {
      if (method == 'managementAgent.probeProvider') {
        requested.add(payload);
        return {'status': 'checking'};
      }
      if (method == 'managementAgent.preferences') {
        return fallback.preferences();
      }
      if (method == 'managementAgent.providers') {
        return fallback.providerSnapshot();
      }
      throw StateError('Unexpected request: $method');
    });
    final settings = controller(client: api);
    await settings.loadPreferences(loadAdapter: () {});

    await settings.probeProvider('codex');

    expect(requested.single, {'provider': 'codex', 'expectedRevision': 7});
    expect(settings.providers.single['probe'], {'status': 'checking'});
    expect(settings.providers.single['handshakeVerified'], isFalse);
  });
}
