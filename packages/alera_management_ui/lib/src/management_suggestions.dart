import 'dart:async';

import 'package:alera_management/alera_management.dart';
import 'package:flutter/material.dart';

typedef ManagementCommand = ({String name, String description, String hint});

List<ManagementCommand> managementCommands(Object? value) => [
  if (value is List)
    for (final item in value)
      if (item case {'name': final String name} when name.isNotEmpty)
        (
          name: name,
          description: item['description'] as String? ?? '',
          hint: item['hint'] as String? ?? '',
        ),
];

/// Names that begin with the query come first, then names and descriptions
/// that contain it. The order of the Agent is kept within each group.
List<ManagementCommand> managementFilterCommands(
  List<ManagementCommand> commands,
  String query,
) {
  final wanted = query.toLowerCase();
  int rank(ManagementCommand command) {
    final name = command.name.toLowerCase();
    if (name.startsWith(wanted)) return 0;
    if (name.contains(wanted)) return 1;
    return command.description.toLowerCase().contains(wanted) ? 2 : 3;
  }

  return [
    for (var group = 0; group < 3; group++)
      ...commands.where((command) => rank(command) == group),
  ];
}

/// What is being written at the caret and may be completed: a command at the
/// start of the message, or a file after an `@`.
({bool command, String query, int start})? managementCompletion(
  TextEditingValue value,
) {
  final selection = value.selection;
  if (!selection.isValid || !selection.isCollapsed) return null;
  final before = value.text.substring(0, selection.baseOffset);
  if (before.startsWith('/') && !before.contains(RegExp(r'\s'))) {
    return (command: true, query: before.substring(1), start: 0);
  }
  final file = RegExp(r'(?:^|\s)@([^\s`@]*)$').firstMatch(before);
  if (file == null) return null;
  final query = file.group(1)!;
  return (
    command: false,
    query: query,
    start: before.length - query.length - 1,
  );
}

/// The name of a project that is being written after a `#`. A heading has a
/// space there. Chinese and Japanese keyboards also write the wide sign.
({String query, int start})? managementProjectCompletion(
  TextEditingValue value,
) {
  final selection = value.selection;
  if (!selection.isValid || !selection.isCollapsed) return null;
  final before = value.text.substring(0, selection.baseOffset);
  final found = RegExp(r'(?:^|\s)[#＃]([^\s`#＃]*)$').firstMatch(before);
  if (found == null) return null;
  final query = found.group(1)!;
  return (query: query, start: before.length - query.length - 1);
}

/// The same where a project can be on another computer. Its name may have
/// spaces and may be followed by one, such as in `#studio web`, so a space
/// belongs to the name only after a word of one of [hosts].
({String query, int start})? managementHostProjectCompletion(
  TextEditingValue value,
  Iterable<String> hosts,
) {
  final short = managementProjectCompletion(value);
  final selection = value.selection;
  if (short != null || !selection.isValid || !selection.isCollapsed) {
    return short;
  }
  final before = value.text.substring(0, selection.baseOffset);
  final found = RegExp(r'(?:^|\s)[#＃]([^\s`#＃][^\n`#＃]*)$').firstMatch(before);
  if (found == null) return null;
  final query = found.group(1)!;
  final written = query.toLowerCase();
  final first = written.split(RegExp(r'[\s/]')).first;
  final named = hosts
      .map((host) => host.toLowerCase())
      .any((host) => host.split(RegExp(r'\s+')).contains(first));
  return named ? (query: query, start: before.length - query.length - 1) : null;
}

/// Replaces the text from [start] to the caret and leaves one space after it.
TextEditingValue managementComplete(
  TextEditingValue value,
  int start,
  String text,
) {
  final after = value.text.substring(value.selection.baseOffset);
  final head =
      '${value.text.substring(0, start)}$text${after.startsWith(' ') ? '' : ' '}';
  return TextEditingValue(
    text: '$head$after',
    selection: TextSelection.collapsed(offset: head.length),
  );
}

typedef ManagementSuggestion = ({String insert, String title, String detail});

/// Choices above the composer. The keyboard stays in the composer.
class ManagementSuggestionList extends StatefulWidget {
  const ManagementSuggestionList({
    super.key,
    required this.items,
    required this.selected,
    required this.onChosen,
    required this.touch,
    this.unavailable = const {},
    this.stacked = false,
  });

  /// The detail stands below the title, and both wrap instead of being cut.
  final bool stacked;
  final List<ManagementSuggestion> items;
  final int selected;
  final ValueChanged<ManagementSuggestion> onChosen;
  final bool touch;

  /// The places of those that show faintly and cannot be chosen.
  final Set<int> unavailable;

  @override
  State<ManagementSuggestionList> createState() =>
      _ManagementSuggestionListState();
}

class _ManagementSuggestionListState extends State<ManagementSuggestionList> {
  final _scroll = ScrollController();
  double get _rowHeight => widget.touch ? 48 : 32;

  @override
  void didUpdateWidget(covariant ManagementSuggestionList oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.selected == widget.selected || !_scroll.hasClients) return;
    final top = widget.selected * _rowHeight;
    final pos = _scroll.position;
    if (top < pos.pixels) {
      pos.jumpTo(top);
    } else if (top + _rowHeight > pos.pixels + pos.viewportDimension) {
      pos.jumpTo(top + _rowHeight - pos.viewportDimension);
    }
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    return Material(
      color: colors.secondaryContainer,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(12),
        side: BorderSide(color: colors.outlineVariant),
      ),
      clipBehavior: Clip.antiAlias,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxHeight: 220),
        child: ListView.builder(
          controller: _scroll,
          shrinkWrap: true,
          padding: EdgeInsets.zero,
          itemExtent: widget.stacked ? null : _rowHeight,
          itemCount: widget.items.length,
          itemBuilder: (context, index) {
            final item = widget.items[index];
            final open = !widget.unavailable.contains(index);
            final titleStyle = open
                ? theme.textTheme.bodyMedium
                : theme.textTheme.bodyMedium?.copyWith(
                    color: colors.onSurfaceVariant,
                  );
            final detailStyle = theme.textTheme.bodySmall?.copyWith(
              color: colors.onSurfaceVariant,
            );
            if (widget.stacked) {
              return InkWell(
                canRequestFocus: false,
                onTap: open ? () => widget.onChosen(item) : null,
                child: Container(
                  constraints: const BoxConstraints(minHeight: 48),
                  color: index == widget.selected
                      ? colors.primary.withValues(alpha: 0.16)
                      : null,
                  padding: const EdgeInsets.symmetric(
                    horizontal: 12,
                    vertical: 6,
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    mainAxisAlignment: MainAxisAlignment.center,
                    children: [
                      Text(item.title, style: titleStyle),
                      if (item.detail.isNotEmpty)
                        Text(item.detail, style: detailStyle),
                    ],
                  ),
                ),
              );
            }
            return InkWell(
              canRequestFocus: false,
              onTap: open ? () => widget.onChosen(item) : null,
              child: Container(
                color: index == widget.selected
                    ? colors.primary.withValues(alpha: 0.16)
                    : null,
                padding: const EdgeInsets.symmetric(horizontal: 12),
                child: Row(
                  children: [
                    Flexible(
                      flex: 2,
                      child: Text(
                        item.title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: open
                            ? theme.textTheme.bodyMedium
                            : theme.textTheme.bodyMedium?.copyWith(
                                color: colors.onSurfaceVariant,
                              ),
                      ),
                    ),
                    const SizedBox(width: 12),
                    Expanded(
                      flex: 3,
                      child: Text(
                        item.detail,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: colors.onSurfaceVariant,
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            );
          },
        ),
      ),
    );
  }
}

typedef ManagementFileSearch = Future<List<ManagementSuggestion>?> Function(
  String query,
);

/// Follows the caret and offers what fits there.
class ManagementSuggestionModel extends ChangeNotifier {
  List<ManagementSuggestion> items = const [];
  int selected = 0;
  int _start = 0;
  int _request = 0;
  Timer? _timer;
  String? _shown;
  String? _searching;
  String? _dismissed;

  void update(
    TextEditingValue value,
    List<ManagementCommand> commands,
    ManagementFileSearch? findFiles, {
    List<ManagementProjectRef>? projects,
  }) {
    if (projects != null && managementProjectCompletion(value) != null) {
      _updateProjects(managementProjectCompletion(value)!, projects);
      return;
    }
    _projects = const [];
    final completion = managementCompletion(value);
    final token = completion == null
        ? null
        : '${completion.command}:${completion.start}:${completion.query}';
    if (token == null) _dismissed = null;
    if (token != null && completion!.command && token != _dismissed) {
      _stop();
      _start = completion.start;
      final next = [
        for (final command in managementFilterCommands(
          commands,
          completion.query,
        ))
          (
            insert: '/${command.name}',
            title: command.hint.isEmpty
                ? '/${command.name}'
                : '/${command.name} ${command.hint}',
            detail: command.description,
          ),
      ];
      _show(token, next);
      return;
    }
    // Polling asks again for the same text. A running search goes on.
    if (token != null && (token == _shown || token == _searching)) return;
    if (token == null || token == _dismissed || findFiles == null) {
      clear();
      return;
    }
    _stop();
    _start = completion!.start;
    _searching = token;
    final request = _request;
    _timer = Timer(const Duration(milliseconds: 120), () async {
      List<ManagementSuggestion>? found;
      try {
        found = await findFiles(completion.query);
      } catch (_) {
        // The path can still be typed.
      }
      if (request == _request) _show(token, found ?? const []);
    });
  }

  List<ManagementProjectRef> _projects = const [];

  void _updateProjects(
    ({String query, int start}) named,
    List<ManagementProjectRef> projects,
  ) {
    final token = '#:${named.start}:${named.query}';
    if (token == _dismissed) {
      clear();
      return;
    }
    _stop();
    _start = named.start;
    final wanted = named.query.toLowerCase();
    _projects = [
      for (final project in projects)
        if (project.name.toLowerCase().contains(wanted)) project,
    ];
    _show(token, [
      for (final project in _projects)
        (insert: '', title: '# ${project.name}', detail: ''),
    ]);
  }

  /// The project that [item] stands for, or null when it is something else.
  ManagementProjectRef? projectOf(ManagementSuggestion item) =>
      _projects.elementAtOrNull(items.indexOf(item));

  /// The draft without the name that led to the choices.
  TextEditingValue withoutName(TextEditingValue value) => TextEditingValue(
    text: value.text.replaceRange(_start, value.selection.baseOffset, ''),
    selection: TextSelection.collapsed(offset: _start),
  );

  void _stop() {
    _timer?.cancel();
    _searching = null;
    _request++;
  }

  void _show(String token, List<ManagementSuggestion> next) {
    _searching = null;
    if (_shown != token) selected = 0;
    _shown = token;
    if (items.isEmpty && next.isEmpty) return;
    items = next;
    if (selected >= next.length) selected = 0;
    notifyListeners();
  }

  void clear() {
    _stop();
    _shown = null;
    if (items.isEmpty) return;
    items = const [];
    notifyListeners();
  }

  /// Hides the choices until something else is written.
  void dismiss() {
    _dismissed = _shown;
    clear();
  }

  void move(int step) {
    selected = (selected + step) % items.length;
    notifyListeners();
  }

  /// Whether the draft already is exactly the selected command.
  bool completes(TextEditingValue value) =>
      items.isNotEmpty && value.text == items[selected].insert;

  TextEditingValue choose(TextEditingValue value, ManagementSuggestion item) =>
      managementComplete(value, _start, item.insert);

  @override
  void dispose() {
    _stop();
    super.dispose();
  }
}
