import 'package:alera_mobile/src/features/runtime/domain/agent_profile_summary.dart';
import 'package:flutter/material.dart';

enum MobileNewTabAction { terminal, agent, retry, discard }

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
}) => showModalBottomSheet<MobileNewTabSelection>(
  context: context,
  showDragHandle: true,
  isScrollControlled: true,
  useSafeArea: true,
  builder: (_) =>
      _NewTabSheet(loadCatalog: loadCatalog, pendingAgent: pendingAgent),
);

class _NewTabSheet extends StatefulWidget {
  const _NewTabSheet({required this.loadCatalog, required this.pendingAgent});
  final Future<MobileAgentTerminalCatalog?> Function() loadCatalog;
  final MobileAgentTerminalChoice? pendingAgent;

  @override
  State<_NewTabSheet> createState() => _NewTabSheetState();
}

class _NewTabSheetState extends State<_NewTabSheet> {
  Future<MobileAgentTerminalCatalog?>? _catalog;

  @override
  void initState() {
    super.initState();
    if (widget.pendingAgent == null) _catalog = widget.loadCatalog();
  }

  void _choose(MobileNewTabAction action, [MobileAgentTerminalChoice? agent]) {
    Navigator.of(context).pop(MobileNewTabSelection(action, agent));
  }

  Widget _heading(String title) => Padding(
    padding: const EdgeInsets.fromLTRB(16, 12, 16, 4),
    child: Text(title, style: Theme.of(context).textTheme.titleSmall),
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

  @override
  Widget build(BuildContext context) {
    final pending = widget.pendingAgent;
    return SafeArea(
      top: false,
      child: ConstrainedBox(
        constraints: BoxConstraints(
          maxHeight: MediaQuery.sizeOf(context).height * .72,
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
              child: Text(
                'New Tab',
                style: Theme.of(context).textTheme.titleLarge,
              ),
            ),
            Flexible(
              child: ListView(
                shrinkWrap: true,
                children: pending != null
                    ? [
                        ListTile(
                          leading: const Icon(Icons.info_outline),
                          title: Text('Pending Agent: ${pending.name}'),
                          subtitle: const Text(
                            'The Host may already have opened this tab. Retry the same request before starting another.',
                          ),
                        ),
                        ListTile(
                          leading: const Icon(Icons.refresh),
                          title: const Text('Retry Agent open'),
                          onTap: () => _choose(MobileNewTabAction.retry),
                        ),
                        ListTile(
                          leading: const Icon(Icons.close),
                          title: const Text('Discard pending request'),
                          onTap: () => _choose(MobileNewTabAction.discard),
                        ),
                      ]
                    : [
                        ListTile(
                          leading: const Icon(Icons.terminal),
                          title: const Text('New Terminal'),
                          onTap: () => _choose(MobileNewTabAction.terminal),
                        ),
                        const Divider(),
                        FutureBuilder<MobileAgentTerminalCatalog?>(
                          future: _catalog,
                          builder: (context, snapshot) {
                            if (snapshot.connectionState !=
                                ConnectionState.done) {
                              return const ListTile(
                                leading: SizedBox.square(
                                  dimension: 20,
                                  child: CircularProgressIndicator(
                                    strokeWidth: 2,
                                  ),
                                ),
                                title: Text('Checking Host Agents…'),
                              );
                            }
                            if (snapshot.hasError) {
                              return ListTile(
                                title: const Text('Could not load Host Agents'),
                                trailing: IconButton(
                                  tooltip: 'Refresh Agent list',
                                  icon: const Icon(Icons.refresh),
                                  onPressed: () {
                                    final catalog = widget.loadCatalog();
                                    setState(() {
                                      _catalog = catalog;
                                    });
                                  },
                                ),
                              );
                            }
                            final catalog = snapshot.data;
                            if (catalog == null) {
                              return const ListTile(
                                leading: Icon(Icons.info_outline),
                                title: Text('Update the Host for Agent tabs'),
                              );
                            }
                            return Column(
                              crossAxisAlignment: CrossAxisAlignment.stretch,
                              children: [
                                _heading('Installed Agents'),
                                if (catalog.installed.isEmpty)
                                  const ListTile(
                                    title: Text(
                                      'No Agent CLIs detected on this Host',
                                    ),
                                  ),
                                for (final agent in catalog.installed)
                                  _agentTile(agent),
                                if (catalog.profiles.isNotEmpty) ...[
                                  const Divider(),
                                  _heading('Saved Agent Profiles'),
                                  for (final agent in catalog.profiles)
                                    _agentTile(agent),
                                ],
                              ],
                            );
                          },
                        ),
                      ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
