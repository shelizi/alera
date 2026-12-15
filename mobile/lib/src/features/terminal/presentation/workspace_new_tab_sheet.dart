import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:flutter/material.dart';

enum MobileNewTabAction { terminal, agent, retry, recover, discard }

class MobileNewTabSelection {
  const MobileNewTabSelection(this.action, [this.agent]);
  final MobileNewTabAction action;
  final MobileAgentTerminalChoice? agent;
}

/// Show the regular terminal immediately; the paired Host supplies its Agent
/// inventory asynchronously. Never guess an Agent list on the phone.
Future<MobileNewTabSelection?> showMobileNewTabSheet(
  BuildContext context, {
  required Future<MobileAgentTerminalCatalog?> Function() loadCatalog,
  MobileAgentTerminalChoice? pendingAgent,
  Future<String?> Function()? loadReceipt,
  bool Function()? isScopeCurrent,
}) => showModalBottomSheet<MobileNewTabSelection>(
  context: context,
  showDragHandle: true,
  isScrollControlled: true,
  useSafeArea: true,
  builder: (_) => _NewTabSheet(
    loadCatalog: loadCatalog,
    pendingAgent: pendingAgent,
    loadReceipt: loadReceipt,
    isScopeCurrent: isScopeCurrent,
  ),
);

class _NewTabSheet extends StatefulWidget {
  const _NewTabSheet({
    required this.loadCatalog,
    required this.pendingAgent,
    required this.loadReceipt,
    required this.isScopeCurrent,
  });
  final Future<MobileAgentTerminalCatalog?> Function() loadCatalog;
  final MobileAgentTerminalChoice? pendingAgent;
  final Future<String?> Function()? loadReceipt;
  final bool Function()? isScopeCurrent;

  @override
  State<_NewTabSheet> createState() => _NewTabSheetState();
}

class _NewTabSheetState extends State<_NewTabSheet> {
  Future<MobileAgentTerminalCatalog?>? _catalog;
  Future<String?>? _receipt;
  final _queryController = TextEditingController();
  bool _searching = false;
  String _query = '';

  @override
  void initState() {
    super.initState();
    if (widget.pendingAgent == null) {
      _catalog = Future.sync(widget.loadCatalog);
    } else if (widget.loadReceipt != null) {
      _receipt = Future.sync(widget.loadReceipt!);
    }
  }

  @override
  void dispose() {
    _queryController.dispose();
    super.dispose();
  }

  bool get _scopeCurrent => widget.isScopeCurrent?.call() ?? true;

  void _choose(MobileNewTabAction action, [MobileAgentTerminalChoice? agent]) {
    Navigator.of(context)
        .pop(_scopeCurrent ? MobileNewTabSelection(action, agent) : null);
  }

  void _refresh() {
    if (!_scopeCurrent) {
      Navigator.of(context).pop();
      return;
    }
    final catalog = Future.sync(widget.loadCatalog);
    setState(() {
      _catalog = catalog;
    });
  }

  void _toggleSearch() {
    setState(() {
      _searching = !_searching;
      if (!_searching) {
        _queryController.clear();
        _query = '';
        FocusScope.of(context).unfocus();
      }
    });
  }

  bool _matches(MobileAgentTerminalChoice agent) =>
      _query.isEmpty ||
      [
        agent.name,
        agent.id,
        agent.agentType,
      ].any((value) => value.toLowerCase().contains(_query));

  Widget _heading(String title) => Padding(
    padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
    child: MobileText(title, style: Theme.of(context).textTheme.titleSmall),
  );

  Widget _agentTile(MobileAgentTerminalChoice agent) => ListTile(
    key: ValueKey('new-tab-agent-${agent.kind.name}-${agent.id}'),
    leading: const Icon(Icons.smart_toy_outlined),
    title: Text(agent.name, maxLines: 2, overflow: TextOverflow.ellipsis),
    subtitle: agent.kind == MobileAgentTerminalKind.profile
        ? Text(agent.agentType)
        : null,
    onTap: () => _choose(MobileNewTabAction.agent, agent),
  );

  Widget _header({required bool loading, required bool pending}) => Padding(
    padding: const EdgeInsets.fromLTRB(16, 0, 4, 4),
    child: Row(
      children: [
        Expanded(
          child: MobileText(
            'New Tab',
            style: Theme.of(context).textTheme.titleLarge,
          ),
        ),
        if (!pending) ...[
          IconButton(
            tooltip: mobileText(
              context,
              _searching ? 'Close Agent search' : 'Search Agents',
            ),
            icon: Icon(_searching ? Icons.close : Icons.search),
            onPressed: _toggleSearch,
          ),
          IconButton(
            tooltip: mobileText(context, 'Refresh Agent list'),
            icon: const Icon(Icons.refresh),
            onPressed: loading ? null : _refresh,
          ),
        ],
      ],
    ),
  );

  List<Widget> _catalogItems(
    AsyncSnapshot<MobileAgentTerminalCatalog?> snapshot,
  ) {
    // During a refresh, never let the old catalog be selected.
    if (snapshot.connectionState != ConnectionState.done) {
      return const [
        ListTile(
          leading: SizedBox.square(
            dimension: 20,
            child: CircularProgressIndicator(strokeWidth: 2),
          ),
          title: MobileText('Checking Host Agents…'),
        ),
      ];
    }
    if (snapshot.hasError) {
      return const [ListTile(title: MobileText('Could not load Host Agents'))];
    }
    final catalog = snapshot.data;
    if (catalog == null) {
      return const [
        ListTile(
          leading: Icon(Icons.info_outline),
          title: MobileText('Update the Host for Agent tabs'),
        ),
      ];
    }
    final installed = catalog.installed.where(_matches).toList();
    final profiles = catalog.profiles.where(_matches).toList();
    if (_query.isNotEmpty && installed.isEmpty && profiles.isEmpty) {
      return const [
        ListTile(title: MobileText('No matching Agents or Profiles')),
      ];
    }
    return [
      if (_query.isEmpty || installed.isNotEmpty) ...[
        _heading('Installed Agents'),
        if (catalog.installed.isEmpty)
          const ListTile(
            title: MobileText('No Agent CLIs detected on this Host'),
          ),
        for (final agent in installed) _agentTile(agent),
      ],
      if (profiles.isNotEmpty) ...[
        if (_query.isEmpty || installed.isNotEmpty) const Divider(),
        _heading('Saved Agent Profiles'),
        for (final agent in profiles) _agentTile(agent),
      ],
    ];
  }

  List<Widget> _pendingItems(MobileAgentTerminalChoice pending) => [
    ListTile(
      leading: const Icon(Icons.info_outline),
      title: MobileText(
        'Pending Agent: {name}',
        values: {'name': pending.name},
      ),
      subtitle: const MobileText(
        'The Host may already have opened this tab. Check the original request before starting another.',
      ),
    ),
    FutureBuilder<String?>(
      future: _receipt,
      builder: (context, receipt) {
        if (receipt.connectionState == ConnectionState.waiting) {
          return const ListTile(
            leading: SizedBox.square(
              dimension: 20,
              child: CircularProgressIndicator(strokeWidth: 2),
            ),
            title: MobileText('Checking original Agent tab…'),
          );
        }
        if (receipt.hasData) {
          return ListTile(
            leading: const Icon(Icons.open_in_new),
            title: const MobileText('Open existing Agent tab'),
            subtitle: const MobileText(
              'Confirmed by the Host. No new Agent will be launched.',
            ),
            onTap: () => _choose(MobileNewTabAction.recover),
          );
        }
        return Column(
          children: [
            ListTile(
              title: MobileText(
                receipt.hasError
                    ? 'Could not check original Agent tab'
                    : 'No confirmed Agent tab found',
              ),
              subtitle: const MobileText(
                'A missing receipt does not prove the Agent was never opened.',
              ),
              trailing: widget.loadReceipt == null
                  ? null
                  : IconButton(
                      tooltip: mobileText(context, 'Check Agent receipt again'),
                      icon: const Icon(Icons.refresh),
                      onPressed: () {
                        final next = Future.sync(widget.loadReceipt!);
                        setState(() {
                          _receipt = next;
                        });
                      },
                    ),
            ),
            ListTile(
              leading: const Icon(Icons.refresh),
              title: const MobileText('Retry Agent open'),
              onTap: () => _choose(MobileNewTabAction.retry),
            ),
          ],
        );
      },
    ),
    ListTile(
      leading: const Icon(Icons.close),
      title: const MobileText('Discard pending request'),
      onTap: () => _choose(MobileNewTabAction.discard),
    ),
  ];

  Widget _body(AsyncSnapshot<MobileAgentTerminalCatalog?> snapshot) {
    final pending = widget.pendingAgent;
    return SafeArea(
      top: false,
      child: AnimatedPadding(
        duration: const Duration(milliseconds: 160),
        padding: EdgeInsets.only(
          bottom: MediaQuery.viewInsetsOf(context).bottom,
        ),
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxHeight: MediaQuery.sizeOf(context).height * .72,
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _header(
                pending: pending != null,
                loading: snapshot.connectionState != ConnectionState.done,
              ),
              if (pending == null && _searching)
                Padding(
                  padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
                  child: TextField(
                    key: const ValueKey('new-tab-agent-search'),
                    controller: _queryController,
                    autofocus: true,
                    decoration: InputDecoration(
                      isDense: true,
                      hintText: mobileText(
                        context,
                        'Search Agents or Profiles',
                      ),
                      prefixIcon: const Icon(Icons.search),
                    ),
                    onChanged: (value) =>
                        setState(() => _query = value.trim().toLowerCase()),
                  ),
                ),
              Flexible(
                child: ListView(
                  shrinkWrap: true,
                  keyboardDismissBehavior:
                      ScrollViewKeyboardDismissBehavior.onDrag,
                  children: pending != null
                      ? _pendingItems(pending)
                      : [
                          ListTile(
                            leading: const Icon(Icons.terminal),
                            title: const MobileText('New Terminal'),
                            onTap: () => _choose(MobileNewTabAction.terminal),
                          ),
                          const Divider(),
                          ..._catalogItems(snapshot),
                        ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) => widget.pendingAgent != null
      ? _body(const AsyncSnapshot.nothing())
      : FutureBuilder<MobileAgentTerminalCatalog?>(
          future: _catalog,
          builder: (context, snapshot) => _body(snapshot),
        );
}
