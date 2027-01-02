import 'dart:async';
import 'dart:convert';

import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/app/share_sheet_anchor.dart';
import 'package:alera_mobile/src/features/automations/application/mobile_automation_providers.dart';
import 'package:alera_mobile/src/features/automations/domain/mobile_automation.dart';
import 'package:alera_mobile/src/features/automations/infra/mobile_runtime_automation_repository.dart';
import 'package:alera_mobile/src/features/automations/presentation/mobile_automation_editor.dart';
import 'package:alera_mobile/src/features/automations/presentation/mobile_automation_detail_widgets.dart';
import 'package:alera_mobile/src/features/automations/presentation/mobile_automation_widgets.dart';
import 'package:alera_mobile/src/features/hosts/domain/paired_host_profile.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:share_plus/share_plus.dart';

class const AutomationsScreen({
  super.key,
  required final PairedHostProfile host,
}) extends ConsumerStatefulWidget {
  @override
  ConsumerState<AutomationsScreen> createState() => _AutomationsScreenState();
}

class _AutomationsScreenState extends ConsumerState<AutomationsScreen> {
  final TextEditingController _search = TextEditingController();
  final TextEditingController _project = TextEditingController();
  final TextEditingController _profile = TextEditingController();
  final TextEditingController _tag = TextEditingController();
  String? _state;
  bool _includeTrashed = false;

  @override
  void dispose() {
    _search.dispose();
    _project.dispose();
    _profile.dispose();
    _tag.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final automations = ref.watch(
      mobileAutomationCatalogProvider(widget.host.id, _includeTrashed),
    );
    return Scaffold(
      appBar: AppBar(
        title: const MobileText('Automations'),
        actions: <Widget>[
          IconButton(
            tooltip: mobileText(context, 'Import'),
            onPressed: () => unawaited(_import(context)),
            icon: const Icon(Icons.file_download),
          ),
          IconButton(
            tooltip: mobileText(context, 'Export'),
            onPressed: () => unawaited(_export()),
            icon: const Icon(Icons.ios_share),
          ),
          IconButton(
            tooltip: mobileText(context, 'Refresh'),
            onPressed: _refresh,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      floatingActionButton: FloatingActionButton.extended(
        onPressed: () => unawaited(_create(context)),
        icon: const Icon(Icons.add),
        label: const MobileText('New Automation'),
      ),
      body: SafeArea(
        child: automations.when(
          loading: () => const Center(child: CircularProgressIndicator()),
          error: (error, _) => _ErrorState(error: error),
          data: (items) {
            final visible = items.where(_matches).toList(growable: false);
            return Column(
              children: <Widget>[
                Padding(
                  padding: AleraTokens.pagePadding,
                  child: Column(
                    children: <Widget>[
                      TextField(
                        controller: _search,
                        decoration: InputDecoration(
                          labelText: mobileText(context, 'Search'),
                          prefixIcon: const Icon(Icons.search),
                        ),
                        onChanged: (_) => setState(() {}),
                      ),
                      const SizedBox(height: AleraTokens.spaceSm),
                      Row(
                        children: <Widget>[
                          Expanded(
                            child: TextField(
                              controller: _project,
                              decoration: InputDecoration(
                                labelText: mobileText(context, 'Project Id'),
                              ),
                              onChanged: (_) => setState(() {}),
                            ),
                          ),
                          const SizedBox(width: AleraTokens.spaceSm),
                          Expanded(
                            child: TextField(
                              controller: _profile,
                              decoration: InputDecoration(
                                labelText: mobileText(context, 'Profile Id'),
                              ),
                              onChanged: (_) => setState(() {}),
                            ),
                          ),
                          const SizedBox(width: AleraTokens.spaceSm),
                          Expanded(
                            child: TextField(
                              controller: _tag,
                              decoration: InputDecoration(
                                labelText: mobileText(context, 'Tag Id'),
                              ),
                              onChanged: (_) => setState(() {}),
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: AleraTokens.spaceSm),
                      Row(
                        children: <Widget>[
                          Expanded(
                            child: DropdownButtonFormField<String?>(
                              initialValue: _state,
                              decoration: InputDecoration(
                                labelText: mobileText(context, 'State'),
                              ),
                              items: const <DropdownMenuItem<String?>>[
                                DropdownMenuItem(
                                  value: null,
                                  child: MobileText('All States'),
                                ),
                                DropdownMenuItem(
                                  value: 'draft',
                                  child: MobileText('Draft'),
                                ),
                                DropdownMenuItem(
                                  value: 'active',
                                  child: MobileText('Active'),
                                ),
                                DropdownMenuItem(
                                  value: 'paused',
                                  child: MobileText('Paused'),
                                ),
                                DropdownMenuItem(
                                  value: 'blocked',
                                  child: MobileText('Blocked'),
                                ),
                                DropdownMenuItem(
                                  value: 'trashed',
                                  child: MobileText('Trashed'),
                                ),
                              ],
                              onChanged: (value) =>
                                  setState(() => _state = value),
                            ),
                          ),
                          const SizedBox(width: AleraTokens.spaceSm),
                          FilterChip(
                            label: const MobileText('Include Trash'),
                            selected: _includeTrashed,
                            onSelected: (value) =>
                                setState(() => _includeTrashed = value),
                          ),
                        ],
                      ),
                    ],
                  ),
                ),
                Expanded(
                  child: visible.isEmpty
                      ? const _EmptyState()
                      : ListView.separated(
                          padding: AleraTokens.pagePadding,
                          itemCount: visible.length,
                          separatorBuilder: (_, _) =>
                              const SizedBox(height: AleraTokens.spaceSm),
                          itemBuilder: (context, index) => MobileAutomationCard(
                            clientFuture: ref.watch(
                              hostConnectionControllerProvider(widget.host.id)
                                  .future,
                            ),
                            automation: visible[index],
                            onChanged: _refresh,
                            onOpen: () =>
                                unawaited(_showDetail(visible[index])),
                          ),
                        ),
                ),
              ],
            );
          },
        ),
      ),
    );
  }

  bool _matches(MobileAutomation item) {
    final query = _search.text.trim().toLowerCase();
    final target = _nested(item.target, _firstKey(item.target));
    final profile = target?['agentProfileId']?.toString() ?? '';
    return (_state == null || item.state == _state) &&
        (_project.text.trim().isEmpty ||
            item.projectId == _project.text.trim()) &&
        (_profile.text.trim().isEmpty || profile == _profile.text.trim()) &&
        (_tag.text.trim().isEmpty || item.tagIds.contains(_tag.text.trim())) &&
        (query.isEmpty ||
            item.name.toLowerCase().contains(query) ||
            item.slug.toLowerCase().contains(query) ||
            item.description.toLowerCase().contains(query));
  }

  MobileRuntimeAutomationRepository? _repository() {
    final connection = ref.read(
      hostConnectionControllerProvider(widget.host.id),
    );
    return connection.value == null
        ? null
        : MobileRuntimeAutomationRepository(connection.value!);
  }

  Future<void> _create(BuildContext context) async {
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.host.id).future,
      );
      final options = await loadMobileAutomationEditorOptions(client);
      if (!context.mounted) return;
      final definition = await showMobileAutomationEditor(
        context,
        options: options,
      );
      if (definition == null || !mounted) return;
      await MobileRuntimeAutomationRepository(client).upsert(definition);
      _refresh();
      _message('Automation created');
    } on Object catch (error) {
      _failure('Could not create automation: {details}', error);
    }
  }

  Future<void> _showDetail(MobileAutomation automation) async {
    try {
      final client = await ref.read(
        hostConnectionControllerProvider(widget.host.id).future,
      );
      final repository = MobileRuntimeAutomationRepository(client);
      final detail = await repository.show(automation.id);
      if (mounted) {
        await showModalBottomSheet<void>(
          context: context,
          isScrollControlled: true,
          builder: (_) => MobileAutomationDetailSheet(
            detail: detail,
            repository: repository,
            client: client,
            onChanged: _refresh,
          ),
        );
      }
    } on Object catch (error) {
      _failure('Could not open automation: {details}', error);
    }
  }

  Future<void> _export() async {
    try {
      final bundle = await _repository()?.exportCatalog();
      if (bundle == null) return;
      await SharePlus.instance.share(
        ShareParams(
          text: jsonEncode(bundle),
          sharePositionOrigin: shareSheetAnchor(),
        ),
      );
    } on Object catch (error) {
      _failure('Could not export automations: {details}', error);
    }
  }

  Future<void> _import(BuildContext context) async {
    try {
      final text = await showDialog<String>(
        context: context,
        builder: (_) => _AutomationJsonDialog(
          title: 'Import Automations',
          label: 'Versioned JSON Catalog',
          action: 'Import',
          parse: (value) => value,
        ),
      );
      if (text == null || text.trim().isEmpty) return;
      final value = jsonDecode(text);
      if (value is! Map) {
        _message('Catalog JSON must be an object.', error: true);
        return;
      }
      final bundle = <String, Object?>{
        for (final entry in value.entries) entry.key.toString(): entry.value,
      };
      if (!context.mounted) return;
      final remap = await _askForRemap(context, bundle);
      if (remap == null) return;
      await _repository()?.importCatalog(<String, Object?>{...bundle}, remap);
      _refresh();
      _message('Automation catalog imported as drafts');
    } on Object catch (error) {
      _failure('Could not import automations: {details}', error);
    }
  }

  Future<Map<String, String>?> _askForRemap(
    BuildContext context,
    Map<String, Object?> bundle,
  ) async {
    final keys = _portableKeys(bundle).toList()..sort();
    if (keys.isEmpty) return const <String, String>{};
    return showDialog<Map<String, String>>(
      context: context,
      builder: (_) => _AutomationJsonDialog(
        title: 'Map Imported Targets',
        label: 'Source Key To Local Id JSON',
        help: 'Every key must map to an existing local id.',
        action: 'Continue',
        invalid: 'Remap must be a JSON object.',
        initialText: jsonEncode(<String, String>{
          for (final key in keys) key: '',
        }),
        parse: (text) {
          final value = jsonDecode(text);
          if (value is! Map) throw const FormatException();
          return <String, String>{
            for (final entry in value.entries)
              if (entry.key is String && entry.value is String)
                entry.key as String: (entry.value as String).trim(),
          };
        },
      ),
    );
  }

  void _refresh() => ref.invalidate(
    mobileAutomationCatalogProvider(widget.host.id, _includeTrashed),
  );

  void _failure(String source, Object error) =>
      _message(source, error: true, values: {'details': error.toString()});

  void _message(
    String source, {
    bool error = false,
    Map<String, Object?> values = const {},
  }) {
    if (!mounted) return;
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(
        content: MobileText(source, values: values),
        backgroundColor: error ? Colors.red : null,
      ),
    );
  }
}

// The route owns the field until its exit animation disposes it.
class _AutomationJsonDialog<T> extends StatefulWidget {
  const _AutomationJsonDialog({
    required this.title,
    required this.label,
    required this.action,
    required this.parse,
    this.help,
    this.invalid,
    this.initialText = '',
  });

  final String title;
  final String label;
  final String action;
  final String? help;
  final String? invalid;
  final String initialText;
  final T Function(String) parse;

  @override
  State<_AutomationJsonDialog<T>> createState() =>
      _AutomationJsonDialogState<T>();
}

class _AutomationJsonDialogState<T> extends State<_AutomationJsonDialog<T>> {
  late final TextEditingController _controller;
  bool _invalid = false;

  @override
  void initState() {
    super.initState();
    _controller = TextEditingController(text: widget.initialText);
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AlertDialog(
    scrollable: true,
    title: MobileText(widget.title),
    content: TextField(
      controller: _controller,
      minLines: 8,
      maxLines: 15,
      decoration: InputDecoration(
        labelText: mobileText(context, widget.label),
        helperText: switch (widget.help) {
          final help? => mobileText(context, help),
          null => null,
        },
        helperMaxLines: 2,
        errorText: switch (widget.invalid) {
          final invalid? when _invalid => mobileText(context, invalid),
          _ => null,
        },
        errorMaxLines: 2,
      ),
      onChanged: (_) {
        if (_invalid) setState(() => _invalid = false);
      },
    ),
    actions: <Widget>[
      TextButton(
        onPressed: () => Navigator.pop(context),
        child: const MobileText('Cancel'),
      ),
      FilledButton(
        onPressed: () {
          try {
            Navigator.pop(context, widget.parse(_controller.text));
          } on FormatException {
            setState(() => _invalid = true);
          }
        },
        child: MobileText(widget.action),
      ),
    ],
  );
}

Set<String> _portableKeys(Map<String, Object?> bundle) {
  final result = <String>{};
  final definitions = bundle['definitions'];
  if (definitions is List) {
    for (final item in definitions.whereType<Map>()) {
      final definition = <String, Object?>{
        for (final entry in item.entries)
          if (entry.key is String) entry.key as String: entry.value,
      };
      if (definition['projectKey'] is String) {
        result.add(definition['projectKey']! as String);
      }
      final target = definition['target'];
      if (target is! Map) continue;
      for (final details in target.values.whereType<Map>()) {
        for (final key in <String>[
          'workspaceKey',
          'sourceWorkspaceKey',
          'tabKey',
          'profileKey',
          'conversationKey',
        ]) {
          final value = details[key];
          if (value is String && value.trim().isNotEmpty) result.add(value);
        }
      }
    }
  }
  final templates = bundle['templates'];
  if (templates is List) {
    for (final item in templates.whereType<Map>()) {
      final projectKey = item['projectKey'];
      if (projectKey is String && projectKey.trim().isNotEmpty) {
        result.add(projectKey.trim());
      }
    }
  }
  return result;
}

Map<String, Object?>? _nested(Map<String, Object?> map, String? key) {
  final value = key == null ? null : map[key];
  return value is Map
      ? <String, Object?>{
          for (final entry in value.entries)
            if (entry.key is String) entry.key as String: entry.value,
        }
      : null;
}

String? _firstKey(Map<String, Object?> map) =>
    map.isEmpty ? null : map.keys.first;

class const _EmptyState() extends StatelessWidget {
  @override
  Widget build(BuildContext context) => const Center(
    child: Padding(
      padding: AleraTokens.pagePadding,
      child: MobileText('No automations are configured on this host.'),
    ),
  );
}

class const _ErrorState({required final Object error}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Center(
    child: Padding(
      padding: AleraTokens.pagePadding,
      child: Text(
        error is UnsupportedError
            ? mobileText(
                context,
                'Update the runtime to manage automations from mobile.',
              )
            : mobileText(context, 'Could not load automations: {details}', {
                'details': error.toString(),
              }),
        textAlign: .center,
      ),
    ),
  );
}
