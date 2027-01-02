import 'package:alera/src/app/localization/alera_localizations.dart';
import 'package:alera/src/app/theme/alera_tokens.dart';
import 'package:alera/src/design_system/chips/alera_chip.dart';
import 'package:alera/src/design_system/feedback/alera_empty_state.dart';
import 'package:alera/src/design_system/forms/alera_search_field.dart';
import 'package:alera/src/design_system/forms/alera_text_field.dart';
import 'package:alera/src/design_system/layout/alera_settings_group.dart';
import 'package:alera/src/design_system/menus/alera_menu_item.dart';
import 'package:alera/src/design_system/surfaces/alera_panel.dart';
import 'package:alera/src/features/language_intelligence/application/language_intelligence_activity.dart';
import 'package:alera/src/features/language_intelligence/application/language_intelligence_status_port.dart';
import 'package:alera/src/features/language_intelligence/application/language_provider_registry.dart';
import 'package:alera/src/features/language_intelligence/application/mobile_language_approval_port.dart';
import 'package:alera/src/features/language_intelligence/presentation/mobile_language_approval_dialog.dart';
import 'package:alera/src/shared/infra/runtime/runtime_host_providers.dart';
import 'package:alera/src/features/settings/domain/alera_settings.dart';
import 'package:alera/src/features/settings/domain/editor_syntax_theme_catalog.dart';
import 'package:alera/src/features/settings/presentation/panes/external_editor_settings_group.dart';
import 'package:alera/src/features/settings/presentation/panes/language_intelligence_settings_group.dart';
import 'package:alera/src/features/settings/presentation/panes/terminal_theme_picker.dart';
import 'package:alera/src/features/settings/presentation/rows/settings_rows.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

class const EditorSettingsPane({
  super.key,
  required final EditorSettings settings,
  required final LanguageExtensionRegistry languageRegistry,
  required final LanguageIntelligenceStatusPort languageStatusPort,
  required final LanguageIntelligenceActivityPort languageActivity,
  required final ValueChanged<EditorSettings Function(EditorSettings)>
  onChanged,
  final String query = '',
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        AleraSettingsGroup(
          title: 'Tabs',
          description: 'Choose how pinned and regular workspace tabs appear.',
          children: <Widget>[
            SettingsSwitchRow(
              key: const ValueKey<String>('editor-two-row-tabs-row'),
              title: 'Two-row tabs',
              description: 'Pinned tabs appear on the first row; regular tabs appear below.',
              value: settings.twoRowTabs,
              onChanged: (value) =>
                  onChanged((settings) => settings.copyWith(twoRowTabs: value)),
            ),
          ],
        ),
        const SizedBox(height: AleraTokens.space16),
        AleraSettingsGroup(
          title: 'Appearance',
          description: 'Syntax highlighting defaults for editor tabs.',
          children: <Widget>[
            _EditorThemePickerSetting(
              value: settings.themeName,
              onChanged: (value) =>
                  onChanged((settings) => settings.copyWith(themeName: value)),
            ),
          ],
        ),
        const SizedBox(height: AleraTokens.space16),
        AleraSettingsGroup(
          title: 'Indentation',
          description: 'Defaults used by editor tabs.',
          children: <Widget>[
            SettingsIntegerRow(
              key: const ValueKey<String>('editor-tab-size-row'),
              title: 'Tab Size',
              description: 'Spaces inserted when pressing tab.',
              value: settings.tabSize,
              min: 1,
              max: 8,
              step: 1,
              suffix: 'spaces',
              onChanged: (value) =>
                  onChanged((settings) => settings.copyWith(tabSize: value)),
            ),
          ],
        ),
        const SizedBox(height: AleraTokens.space16),
        AleraSettingsGroup(
          title: 'Autosave',
          description: 'Save dirty editor tabs after they have been idle.',
          children: <Widget>[
            SettingsSwitchRow(
              key: const ValueKey<String>('editor-autosave-row'),
              title: 'Autosave',
              description: 'Automatically save editor changes after a pause.',
              value: settings.autosaveEnabled,
              onChanged: (value) => onChanged(
                (settings) => settings.copyWith(autosaveEnabled: value),
              ),
            ),
            SettingsIntegerRow(
              key: const ValueKey<String>('editor-autosave-delay-row'),
              title: 'Autosave Delay',
              description: 'Idle time before saving editor changes.',
              value: settings.effectiveAutosaveDelaySeconds,
              min: EditorSettings.minAutosaveDelaySeconds,
              max: EditorSettings.maxAutosaveDelaySeconds,
              step: 1,
              suffix: 'seconds',
              onChanged: (value) => onChanged(
                (settings) => settings.copyWith(autosaveDelaySeconds: value),
              ),
            ),
          ],
        ),
        const SizedBox(height: AleraTokens.space16),
        AleraSettingsGroup(
          title: 'Quick Open',
          description: 'Control dependency and build directories that Quick Open never indexes.',
          children: <Widget>[
            _QuickOpenExcludedDirectoriesSetting(
              value: settings.quickOpenExcludedDirectories,
              onChanged: (value) => onChanged(
                (settings) =>
                    settings.copyWith(quickOpenExcludedDirectories: value),
              ),
            ),
          ],
        ),
        const SizedBox(height: AleraTokens.space16),
        LanguageIntelligenceSettingsGroup(
          settings: settings,
          registry: languageRegistry,
          statusPort: languageStatusPort,
          activity: languageActivity,
          onChanged: onChanged,
          query: query,
        ),
        const SizedBox(height: AleraTokens.space16),
        AleraSettingsGroup(
          title: 'Mobile language navigation',
          description: 'Review and approve the Host language server for a trusted workspace.',
          children: [
            Align(
              alignment: Alignment.centerLeft,
              child: Padding(
                padding: const EdgeInsets.all(AleraTokens.space16),
                child: OutlinedButton.icon(
                  icon: const Icon(Icons.phone_android),
                  label: Text(context.tr('Manage mobile language navigation')),
                  onPressed: () => showDialog<void>(
                    context: context,
                    builder: (_) => Consumer(
                      builder: (context, ref, _) =>
                          MobileLanguageApprovalDialog(
                            port: MobileLanguageApprovalPort(
                              ref.read(runtimeHostClientProvider),
                            ),
                            registry: languageRegistry,
                            statusPort: languageStatusPort,
                            settings: settings,
                          ),
                    ),
                  ),
                ),
              ),
            ),
          ],
        ),
        const SizedBox(height: AleraTokens.space16),
        ExternalEditorSettingsGroup(settings: settings, onChanged: onChanged),
      ],
    );
  }
}

class const _QuickOpenExcludedDirectoriesSetting({
  required final List<String> value,
  required final ValueChanged<List<String>> onChanged,
}) extends StatefulWidget {
  @override
  State<_QuickOpenExcludedDirectoriesSetting> createState() =>
      _QuickOpenExcludedDirectoriesSettingState();
}

class _QuickOpenExcludedDirectoriesSettingState
    extends State<_QuickOpenExcludedDirectoriesSetting> {
  final TextEditingController _controller = TextEditingController();

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  void _add() {
    final value = _controller.text.trim();
    if (value.isEmpty || value.contains('/') || value.contains(r'\')) {
      return;
    }
    final normalized = value.toLowerCase();
    if (widget.value.any((item) => item.toLowerCase() == normalized)) {
      _controller.clear();
      return;
    }
    widget.onChanged(<String>[...widget.value, value]);
    _controller.clear();
  }

  void _remove(String value) {
    widget.onChanged(
      widget.value.where((item) => item != value).toList(growable: false),
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.all(AleraTokens.space16),
      child: Column(
        crossAxisAlignment: .stretch,
        children: <Widget>[
          Text(
            context.tr('Excluded Directory Names'),
            style: theme.textTheme.bodyMedium?.copyWith(
              color: AleraTokens.foreground,
              fontWeight: .w500,
            ),
          ),
          const SizedBox(height: AleraTokens.space4),
          Text(
            context.tr(
              'These directory names are never indexed, even when Git-ignored files are included. Matching is case-insensitive.',
            ),
            style: theme.textTheme.bodySmall?.copyWith(
              color: AleraTokens.foregroundMuted,
            ),
          ),
          const SizedBox(height: AleraTokens.space12),
          Wrap(
            spacing: AleraTokens.space6,
            runSpacing: AleraTokens.space6,
            children: <Widget>[
              for (final directory in widget.value)
                AleraChip(
                  key: ValueKey<String>(
                    'quick-open-excluded-directory-$directory',
                  ),
                  label: directory,
                  onRemove: () => _remove(directory),
                ),
            ],
          ),
          const SizedBox(height: AleraTokens.space12),
          Row(
            crossAxisAlignment: .start,
            children: <Widget>[
              Expanded(
                child: AleraTextField(
                  key: const ValueKey<String>(
                    'quick-open-excluded-directory-input',
                  ),
                  controller: _controller,
                  hintText: 'Directory name, e.g. generated',
                  onSubmitted: (_) => _add(),
                ),
              ),
              const SizedBox(width: AleraTokens.space8),
              FilledButton(
                key: const ValueKey<String>(
                  'quick-open-excluded-directory-add',
                ),
                onPressed: _add,
                child: Text(context.tr('Add')),
              ),
            ],
          ),
          const SizedBox(height: AleraTokens.space8),
          Row(
            children: <Widget>[
              Expanded(
                child: Text(
                  context.tr('.git, .hg, and .svn are always excluded.'),
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: AleraTokens.foregroundMuted,
                  ),
                ),
              ),
              TextButton(
                key: const ValueKey<String>(
                  'quick-open-excluded-directory-reset',
                ),
                onPressed: () => widget.onChanged(
                  EditorSettings.defaultQuickOpenExcludedDirectories,
                ),
                child: Text(context.tr('Restore Defaults')),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class const _EditorThemePickerSetting({
  required final String value,
  required final ValueChanged<String> onChanged,
}) extends StatefulWidget {
  @override
  State<_EditorThemePickerSetting> createState() =>
      _EditorThemePickerSettingState();
}

@visibleForTesting
Widget buildEditorThemePickerSettingForTesting({
  required String value,
  required ValueChanged<String> onChanged,
}) {
  return _EditorThemePickerSetting(value: value, onChanged: onChanged);
}

class _EditorThemePickerSettingState extends State<_EditorThemePickerSetting> {
  final TextEditingController _controller = TextEditingController();
  int _highlightedIndex = -1;

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  List<EditorSyntaxThemeEntry> get _filteredThemes {
    final names = filterOrdered(editorSyntaxThemeNames, _controller.text);
    return names
        .map(editorSyntaxThemeEntryForName)
        .whereType<EditorSyntaxThemeEntry>()
        .toList(growable: false);
  }

  EditorSyntaxThemeEntry get _selectedTheme {
    return editorSyntaxThemeEntryForName(widget.value) ??
        editorSyntaxThemeCatalog.first;
  }

  void _selectTheme(EditorSyntaxThemeEntry entry) {
    if (entry.name != widget.value) {
      widget.onChanged(entry.name);
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final selected = _selectedTheme;
    final filteredThemes = _filteredThemes;
    final searchAndList = _EditorThemeSearchList(
      controller: _controller,
      selectedName: selected.name,
      themes: filteredThemes,
      highlightedIndex: _highlightedIndex,
      onQueryChanged: (_) => setState(() => _highlightedIndex = -1),
      onHoverTheme: (index) => setState(() => _highlightedIndex = index),
      onSelectTheme: _selectTheme,
    );

    return Padding(
      padding: const EdgeInsets.all(AleraTokens.space16),
      child: Column(
        crossAxisAlignment: .start,
        children: <Widget>[
          Text(
            context.tr('Theme Preset'),
            style: theme.textTheme.bodyMedium?.copyWith(
              color: AleraTokens.foreground,
              fontWeight: .w500,
            ),
          ),
          const SizedBox(height: AleraTokens.space4),
          Text(
            context.tr('Search and select a syntax highlighting theme.'),
            style: theme.textTheme.bodySmall?.copyWith(
              color: AleraTokens.foregroundMuted,
            ),
          ),
          const SizedBox(height: AleraTokens.space12),
          LayoutBuilder(
            builder: (context, constraints) {
              if (constraints.maxWidth < 560) {
                return Column(
                  crossAxisAlignment: .stretch,
                  children: <Widget>[
                    searchAndList,
                    const SizedBox(height: AleraTokens.space12),
                    _EditorThemePreview(entry: selected),
                  ],
                );
              }
              return Row(
                crossAxisAlignment: .start,
                children: <Widget>[
                  Expanded(child: searchAndList),
                  const SizedBox(width: AleraTokens.space16),
                  SizedBox(
                    width: 280,
                    child: _EditorThemePreview(entry: selected),
                  ),
                ],
              );
            },
          ),
        ],
      ),
    );
  }
}

class const _EditorThemeSearchList({
  required final TextEditingController controller,
  required final String selectedName,
  required final List<EditorSyntaxThemeEntry> themes,
  required final int highlightedIndex,
  required final ValueChanged<String> onQueryChanged,
  required final ValueChanged<int> onHoverTheme,
  required final ValueChanged<EditorSyntaxThemeEntry> onSelectTheme,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Column(
      crossAxisAlignment: .stretch,
      children: <Widget>[
        AleraSearchField(
          key: const ValueKey<String>('editor-theme-search-field'),
          controller: controller,
          hintText: 'Search syntax themes',
          onChanged: onQueryChanged,
        ),
        const SizedBox(height: AleraTokens.space8),
        AleraPanel(
          backgroundColor: AleraTokens.surface,
          borderRadius: AleraTokens.radiusMd,
          children: <Widget>[
            Padding(
              padding: const EdgeInsets.symmetric(
                horizontal: AleraTokens.space12,
                vertical: AleraTokens.space8,
              ),
              child: Row(
                children: <Widget>[
                  Expanded(
                    child: Text(
                      context.tr('Selected: $selectedName'),
                      overflow: .ellipsis,
                      maxLines: 1,
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: AleraTokens.foregroundMuted,
                      ),
                    ),
                  ),
                  const SizedBox(width: AleraTokens.space8),
                  Text(
                    context.tr(
                      'Showing ${themes.length} of '
                      '${editorSyntaxThemeCatalog.length}',
                    ),
                    style: theme.textTheme.bodySmall?.copyWith(
                      color: AleraTokens.foregroundMuted,
                    ),
                  ),
                ],
              ),
            ),
            ConstrainedBox(
              constraints: const BoxConstraints(
                maxHeight: kPickerMenuMaxHeight,
              ),
              child: themes.isEmpty
                  ? const AleraEmptyState(message: 'No themes found.')
                  : ListView.builder(
                      shrinkWrap: true,
                      padding: const EdgeInsets.symmetric(
                        vertical: AleraTokens.space4,
                      ),
                      itemCount: themes.length,
                      itemBuilder: (context, index) {
                        final entry = themes[index];
                        return AleraMenuItem(
                          label: entry.name,
                          localizeLabel: false,
                          highlightQuery: controller.text,
                          active: index == highlightedIndex,
                          selected: entry.name == selectedName,
                          leading: _EditorThemeColorDots(entry: entry),
                          onHover: () => onHoverTheme(index),
                          onTap: () => onSelectTheme(entry),
                        );
                      },
                    ),
            ),
          ],
        ),
      ],
    );
  }
}

class const _EditorThemeColorDots({required final EditorSyntaxThemeEntry entry})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return SizedBox(
      width: 18,
      height: 12,
      child: Row(
        children: <Widget>[
          ThemeColorDot(color: _editorThemeColor(entry, 'keyword')),
          ThemeColorDot(color: _editorThemeColor(entry, 'string')),
          ThemeColorDot(color: _editorThemeColor(entry, 'title')),
        ],
      ),
    );
  }
}

class const _EditorThemePreview({required final EditorSyntaxThemeEntry entry})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final root = entry.theme['root'];
    final foreground = root?.color ?? AleraTokens.foreground;
    final background = root?.backgroundColor ?? AleraTokens.bg;
    final monoStyle = theme.textTheme.bodySmall?.copyWith(
      fontFamily: 'JetBrains Mono',
      color: foreground,
      height: 1.45,
    );

    return Container(
      decoration: BoxDecoration(
        color: background,
        borderRadius: BorderRadius.circular(AleraTokens.radiusMd),
        border: Border.all(color: AleraTokens.border),
      ),
      padding: const EdgeInsets.all(AleraTokens.space12),
      child: DefaultTextStyle.merge(
        style: monoStyle,
        child: Column(
          crossAxisAlignment: .start,
          children: <Widget>[
            Row(
              children: <Widget>[
                Container(
                  width: 8,
                  height: 8,
                  decoration: BoxDecoration(
                    color: _editorThemeColor(entry, 'string'),
                    borderRadius: BorderRadius.circular(AleraTokens.radiusPill),
                  ),
                ),
                const SizedBox(width: AleraTokens.space8),
                Expanded(
                  child: Text(
                    entry.name,
                    overflow: .ellipsis,
                    maxLines: 1,
                    style: monoStyle?.copyWith(
                      color: foreground.withValues(alpha: 0.75),
                    ),
                  ),
                ),
              ],
            ),
            const SizedBox(height: AleraTokens.space12),
            Text.rich(
              TextSpan(
                style: monoStyle,
                children: <InlineSpan>[
                  TextSpan(
                    text: 'class ',
                    style: _editorThemeStyle(entry, 'keyword'),
                  ),
                  TextSpan(
                    text: 'ThemePreview',
                    style: _editorThemeStyle(entry, 'title.class_'),
                  ),
                  const TextSpan(text: ' {'),
                ],
              ),
              maxLines: 1,
              overflow: .ellipsis,
            ),
            Text.rich(
              TextSpan(
                style: monoStyle,
                children: <InlineSpan>[
                  const TextSpan(text: '  '),
                  TextSpan(
                    text: 'final ',
                    style: _editorThemeStyle(entry, 'keyword'),
                  ),
                  TextSpan(
                    text: 'name',
                    style: _editorThemeStyle(entry, 'variable'),
                  ),
                  const TextSpan(text: ' = '),
                  TextSpan(
                    text: "'Alera'",
                    style: _editorThemeStyle(entry, 'string'),
                  ),
                  const TextSpan(text: ';'),
                ],
              ),
              maxLines: 1,
              overflow: .ellipsis,
            ),
            Text.rich(
              TextSpan(
                style: monoStyle,
                children: <InlineSpan>[
                  const TextSpan(text: '  '),
                  TextSpan(
                    text: '// Syntax colors',
                    style: _editorThemeStyle(entry, 'comment'),
                  ),
                ],
              ),
              maxLines: 1,
              overflow: .ellipsis,
            ),
            const Text('}'),
          ],
        ),
      ),
    );
  }
}

TextStyle? _editorThemeStyle(EditorSyntaxThemeEntry entry, String token) {
  return entry.theme[token] ??
      entry.theme[_editorThemeTokenFallback(token)] ??
      entry.theme['root'];
}

String _editorThemeTokenFallback(String token) {
  return switch (token) {
    'title.class_' => 'class-title',
    _ => 'root',
  };
}

Color _editorThemeColor(EditorSyntaxThemeEntry entry, String token) {
  return _editorThemeStyle(entry, token)?.color ??
      entry.theme['root']?.color ??
      AleraTokens.foreground;
}
