import 'dart:async';

import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/features/language_intelligence/application/language_intelligence_status_port.dart';
import 'package:alera/src/features/language_intelligence/application/language_provider_registry.dart';
import 'package:alera/src/features/language_intelligence/application/mobile_language_approval_port.dart';
import 'package:alera/src/features/language_intelligence/domain/language_intelligence_status.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:flutter/material.dart';

/// Local desktop settings only; never launches or installs a server.
class MobileLanguageApprovalDialog extends StatefulWidget {
  const MobileLanguageApprovalDialog({
    super.key,
    required this.port,
    required this.registry,
    required this.statusPort,
    required this.settings,
  });
  final MobileLanguageApprovalPort port;
  final LanguageExtensionRegistry registry;
  final LanguageIntelligenceStatusPort statusPort;
  final EditorSettings settings;

  @override
  State<MobileLanguageApprovalDialog> createState() =>
      _MobileLanguageApprovalDialogState();
}

class _MobileLanguageApprovalDialogState
    extends State<MobileLanguageApprovalDialog> {
  final _executable = TextEditingController();
  final _entry = TextEditingController();
  List<MobileLanguageWorkspace> _workspaces = const [];
  MobileLanguageApprovalSnapshot? _snapshot;
  String? _workspaceId, _language, _providerId;
  bool _busy = true;
  bool _confirming = false;
  String? _error;
  StreamSubscription<Object?>? _changes;

  @override
  void initState() {
    super.initState();
    _changes = widget.port.client.runtimeEvents
        .where(
          (event) =>
              event.name == 'projectsChanged' ||
              event.name == 'workspacesChanged' ||
              event.name == 'runtimeSettingsChanged',
        )
        .listen((_) => unawaited(_follow()));
    unawaited(_refresh());
  }

  /// Takes a change without undoing what is typed: the form is filled again
  /// only when the approvals of the shown workspace changed.
  Future<void> _follow() async {
    if (_busy || _confirming) return;
    try {
      final workspaces = await widget.port.workspaces();
      final id = _workspaceId;
      final shown = _snapshot;
      if (!mounted || _busy || _confirming) return;
      if (shown == null || !workspaces.any((item) => item.id == id)) {
        await _refresh();
        return;
      }
      setState(() => _workspaces = workspaces);
      final now = await widget.port.snapshot(id!);
      if (!mounted || _busy || _workspaceId != id) return;
      if (now.revision != shown.revision || now.root != shown.root) {
        setState(() {
          _snapshot = now;
          _language = now.catalog.containsKey(_language)
              ? _language
              : now.catalog.keys.first;
          _fillProvider();
        });
      }
    } on Object {
      // The shown form stays; the button is there to read it again.
    }
  }

  @override
  void dispose() {
    unawaited(_changes?.cancel());
    _executable.dispose();
    _entry.dispose();
    super.dispose();
  }

  void _begin() => setState(() {
    _busy = true;
    _error = null;
  });
  void _end() {
    if (mounted) {
      setState(() {
        _busy = false;
        _confirming = false;
      });
    }
  }

  void _fail() {
    if (mounted) {
      setState(() {
        _error =
            'Host approval could not be verified. Refresh and review again.';
        _snapshot = null;
      });
    }
  }

  Future<void> _refresh() async {
    _begin();
    try {
      final workspaces = await widget.port.workspaces();
      if (!mounted) return;
      final id = workspaces.any((item) => item.id == _workspaceId)
          ? _workspaceId
          : (workspaces.isEmpty ? null : workspaces.first.id);
      setState(() {
        _workspaces = workspaces;
        _workspaceId = id;
        _snapshot = null;
      });
      if (id != null) await _loadSnapshot(id);
    } on Object {
      _fail();
    } finally {
      _end();
    }
  }

  Future<void> _selectWorkspace(String? id) async {
    if (_busy || id == null) return;
    _begin();
    setState(() {
      _workspaceId = id;
      _snapshot = null;
    });
    try {
      await _loadSnapshot(id);
    } on Object {
      _fail();
    } finally {
      _end();
    }
  }

  Future<void> _loadSnapshot(String id) async {
    final snapshot = await widget.port.snapshot(id);
    if (!mounted || _workspaceId != id) return;
    setState(() {
      _snapshot = snapshot;
      _language = snapshot.catalog.containsKey(_language)
          ? _language
          : snapshot.catalog.keys.first;
      _fillProvider();
    });
  }

  void _fillProvider() {
    final snapshot = _snapshot;
    final language = _language;
    if (snapshot == null || language == null) return;
    final approved = snapshot.servers[language];
    final desktop = widget.registry.languageForId(language);
    final activation = desktop == null
        ? null
        : widget.settings.languageIntelligence.forLanguage(desktop.id);
    final catalog = snapshot.catalog[language]!;
    final preferred = activation?.semanticProviderId;
    _providerId =
        approved?.providerId ??
        (catalog.any((provider) => provider.id == preferred)
            ? preferred
            : catalog.first.id);
    _executable.text =
        approved?.executable ??
        (activation?.semanticProviderId == null ||
                activation?.semanticProviderId == _providerId
            ? activation?.executablePath ?? ''
            : '');
    _entry.text = approved?.nodeEntrypoint ?? '';
  }

  Future<void> _resolveDesktop() async {
    if (_busy) return;
    final id = _language;
    final descriptor = id == null ? null : widget.registry.languageForId(id);
    if (descriptor == null) return;
    final activation = widget.settings.languageIntelligence.forLanguage(
      descriptor.id,
    );
    final provider = widget.registry.semanticProviderFor(
      descriptor.id,
      preferredProviderId: _providerId,
    );
    if (provider == null || provider.id != _providerId) return;
    final configured = widget.registry.semanticProviderFor(
      descriptor.id,
      preferredProviderId: activation.semanticProviderId,
    );
    _begin();
    try {
      final result = await widget.statusPort.resolve(
        provider: provider,
        settings: activation.copyWith(
          enabled: true,
          semanticProviderId: provider.id,
          executablePath: configured?.id == provider.id
              ? activation.executablePath
              : null,
          extraArgs: const [],
        ),
      );
      if (!mounted) return;
      if (result.kind != LanguageIntelligenceStatusKind.ready ||
          result.executable == null) {
        setState(
          () => _error = 'No installed executable resolved. Choose an installed server path.',
        );
        return;
      }
      setState(() {
        _executable.text = result.executable!;
        _entry.clear();
      });
    } on Object {
      if (mounted) {
        setState(() => _error = 'Could not resolve the desktop server.');
      }
    } finally {
      _end();
    }
  }

  Future<void> _review({required bool revoke}) async {
    final snapshot = _snapshot;
    final language = _language;
    final providerId = _providerId;
    if (_busy ||
        snapshot == null ||
        !snapshot.storageAvailable ||
        language == null ||
        providerId == null) {
      return;
    }
    if (!revoke && _executable.text.trim().isEmpty) {
      setState(
        () => _error = 'Choose an installed language server executable.',
      );
      return;
    }
    _begin();
    try {
      final review = await widget.port.review(
        snapshot,
        language,
        revoke
            ? null
            : (
                providerId: providerId,
                executable: _executable.text.trim(),
                nodeEntrypoint: _entry.text.trim().isEmpty
                    ? null
                    : _entry.text.trim(),
              ),
      );
      if (!mounted) return;
      final server = review.server;
      final provider = snapshot.catalog[language]!.firstWhere(
        (item) => item.id == providerId,
      );
      setState(() => _confirming = true);
      final confirmed = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(
            context.tr(
              revoke
                  ? 'Revoke mobile language navigation?'
                  : 'Approve mobile language navigation?',
            ),
          ),
          content: SizedBox(
            width: 460,
            child: SingleChildScrollView(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(context.tr('Workspace')),
                  SelectableText(snapshot.root),
                  const SizedBox(height: AleraTokens.space12),
                  Text(language),
                  if (server != null) ...[
                    Text(server.providerId),
                    SelectableText(server.executable),
                    if (server.nodeEntrypoint != null)
                      SelectableText(server.nodeEntrypoint!),
                    SelectableText(provider.arguments.join(' ')),
                    const SizedBox(height: AleraTokens.space12),
                    Text(
                      context.tr(
                        'Language servers can run project tooling while indexing. Approve only trusted workspaces and installed servers.',
                      ),
                    ),
                  ],
                  const SizedBox(height: AleraTokens.space12),
                  Text(
                    context.tr(
                      snapshot.sessionOnly
                          ? 'Applies to the current Host process only. A startup-sealed policy may still apply after restart.'
                          : 'Approval changes persist across Host restarts using the local OS credential store.',
                    ),
                  ),
                ],
              ),
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: Text(context.tr('Cancel')),
            ),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: Text(context.tr(revoke ? 'Revoke' : 'Approve')),
            ),
          ],
        ),
      );
      if (!mounted || confirmed != true) return;
      setState(() => _confirming = false);
      final updated = await widget.port.apply(review);
      if (!mounted) return;
      setState(() {
        _snapshot = updated;
        _fillProvider();
      });
    } on Object {
      _fail();
    } finally {
      _end();
    }
  }

  Widget _field(String label, TextEditingController controller) => TextField(
    controller: controller,
    enabled: !_busy,
    decoration: InputDecoration(labelText: context.tr(label)),
  );

  @override
  Widget build(BuildContext context) {
    final snapshot = _snapshot;
    final language = _language;
    final providers =
        snapshot?.catalog[language] ?? const <MobileLanguageProvider>[];
    final approved = snapshot?.servers[language] != null;
    final enabled = snapshot?.enabled.contains(language) == true;
    final canEdit = !_busy && snapshot?.storageAvailable == true;
    return AlertDialog(
      title: Text(context.tr('Mobile language navigation')),
      content: SizedBox(
        width: 570,
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(
                context.tr(
                  'Approve an installed language server for a specific trusted workspace. No Host restart is required.',
                ),
              ),
              const SizedBox(height: AleraTokens.space12),
              if (_busy && !_confirming) const LinearProgressIndicator(),
              if (_error != null)
                Text(
                  context.tr(_error!),
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
              if (_workspaces.isEmpty && !_busy)
                Text(context.tr('No active workspace is available.')),
              if (_workspaces.isNotEmpty) ...[
                Text(context.tr('Workspace')),
                DropdownButton<String>(
                  isExpanded: true,
                  value: _workspaceId,
                  items: [
                    for (final workspace in _workspaces)
                      DropdownMenuItem(
                        value: workspace.id,
                        child: Text(
                          '${workspace.name} · ${workspace.path}',
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                  ],
                  onChanged: _busy
                      ? null
                      : (id) => unawaited(_selectWorkspace(id)),
                ),
              ],
              if (snapshot != null) ...[
                if (!snapshot.storageAvailable)
                  Text(
                    context.tr(
                      'Local credential storage is unavailable. Navigation is disabled. Unlock the credential store and restart the Host.',
                    ),
                    style: TextStyle(
                      color: Theme.of(context).colorScheme.error,
                    ),
                  ),
                SelectableText(snapshot.root),
                const SizedBox(height: AleraTokens.space12),
                Text(context.tr('Language')),
                DropdownButton<String>(
                  isExpanded: true,
                  value: language,
                  items: [
                    for (final id in snapshot.catalog.keys)
                      DropdownMenuItem(
                        value: id,
                        child: Text(
                          widget.registry.languageForId(id)?.displayName ?? id,
                        ),
                      ),
                  ],
                  onChanged: _busy
                      ? null
                      : (value) => setState(() {
                          _language = value;
                          _fillProvider();
                        }),
                ),
                Text(
                  context.tr(
                    enabled
                        ? 'Approved for mobile'
                        : approved
                        ? 'Approved server is unavailable'
                        : 'Not approved for mobile',
                  ),
                ),
                Text(context.tr('Provider')),
                DropdownButton<String>(
                  isExpanded: true,
                  value: _providerId,
                  items: [
                    for (final provider in providers)
                      DropdownMenuItem(
                        value: provider.id,
                        child: Text(provider.program),
                      ),
                  ],
                  onChanged: _busy
                      ? null
                      : (value) => setState(() {
                          _providerId = value;
                          _executable.clear();
                          _entry.clear();
                        }),
                ),
                _field('Installed executable', _executable),
                _field('Node entrypoint (optional)', _entry),
                const SizedBox(height: AleraTokens.space8),
                Align(
                  alignment: Alignment.centerLeft,
                  child: TextButton.icon(
                    icon: const Icon(Icons.search),
                    label: Text(context.tr('Resolve existing desktop server')),
                    onPressed: canEdit ? _resolveDesktop : null,
                  ),
                ),
                Text(
                  context.tr(
                    'Host uses the reviewed provider arguments. Custom desktop arguments are not copied.',
                  ),
                ),
                const SizedBox(height: AleraTokens.space12),
                Wrap(
                  spacing: AleraTokens.space8,
                  runSpacing: AleraTokens.space8,
                  children: [
                    FilledButton(
                      onPressed: canEdit ? () => _review(revoke: false) : null,
                      child: Text(context.tr('Review and approve')),
                    ),
                    if (approved)
                      OutlinedButton(
                        onPressed: canEdit ? () => _review(revoke: true) : null,
                        child: Text(context.tr('Revoke')),
                      ),
                  ],
                ),
              ],
              const SizedBox(height: AleraTokens.space12),
              if (snapshot != null)
                Text(
                  context.tr(
                    snapshot.sessionOnly
                        ? 'Interactive approval is for the current Host process only.'
                        : 'Approval changes persist across Host restarts using the local OS credential store.',
                  ),
                ),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: _busy ? null : _refresh,
          child: Text(context.tr('Refresh')),
        ),
        TextButton(
          onPressed: _busy ? null : () => Navigator.pop(context),
          child: Text(context.tr('Close')),
        ),
      ],
    );
  }
}
