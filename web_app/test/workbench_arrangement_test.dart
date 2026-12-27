import 'dart:convert';

import 'package:alera_web/src/app/theme/alera_web_tokens.dart';
import 'package:alera_web/src/features/workbench/application/workspace_file_actions.dart';
import 'package:alera_web/src/features/workbench/domain/tab_order.dart';
import 'package:alera_web/src/features/workbench/domain/diff_options.dart';
import 'package:alera_web/src/features/workbench/domain/workbench_layout.dart';
import 'package:alera_web/src/features/workbench/presentation/add_project_dialog.dart';
import 'package:alera_web/src/features/workbench/presentation/agents_page.dart';
import 'package:alera_web/src/features/workbench/presentation/command_palette.dart';
import 'package:alera_web/src/features/workbench/presentation/image_document.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';

List<String> _arranged(List<String> tabs, List<String> saved) => arrangeTabs(
  tabs,
  saved: saved,
  keyOf: (tab) => tab,
  isPinned: (tab) => tab.startsWith('p'),
);

void main() {
  test('tabs keep the chosen order, pinned first and new ones last', () {
    expect(_arranged(['a', 'b', 'p', 'new'], ['b', 'gone', 'a', 'p']), [
      'p',
      'b',
      'a',
      'new',
    ]);
    expect(_arranged(['b', 'a'], const []), ['b', 'a']);
  });

  test('a moved tab goes to the gap it was dropped in', () {
    List<String> move(String tab, List<String> group, int gap) =>
        moveTab(['a', 'x', 'b', 'c'], tab, group: group, gap: gap);
    // Another pane holds x.
    const group = ['a', 'b', 'c'];
    expect(move('a', group, 2), ['x', 'b', 'a', 'c']);
    expect(move('c', group, 0), ['c', 'a', 'x', 'b']);
    expect(move('a', group, 3), ['x', 'b', 'c', 'a']);
    expect(move('x', group, 3), ['a', 'b', 'c', 'x']);
    expect(move('a', const [], 0), ['x', 'b', 'c', 'a']);
  });

  test('the layout survives a visit and forgets the oldest tab orders', () {
    var layout = const WorkbenchLayout(
      sidebarWidth: 250,
      panelCollapsed: true,
      panel: .search,
      diff: .new(wordWrap: true, whitespace: .ignoreAll),
    );
    for (var index = 0; index < 60; index++) {
      layout = layout.withTabOrder('$index', ['tab']);
    }
    final read = WorkbenchLayout.fromJson(
      jsonDecode(jsonEncode(layout.toJson())) as Map<String, Object?>,
    );
    expect(read.sidebarWidth, 250);
    expect(read.panelCollapsed, isTrue);
    expect(read.panel, WorkbenchPanel.search);
    expect(read.diff.wordWrap, isTrue);
    expect(read.diff.sideBySide, isTrue);
    expect(read.diff.whitespace, DiffWhitespace.ignoreAll);
    expect(read.tabOrders, hasLength(50));
    expect(read.tabOrders.keys.last, '59');
  });

  test('the history panel of before is now part of Source Control', () {
    final read = WorkbenchLayout.fromJson({
      ...const WorkbenchLayout().toJson(),
      'panel': 'history',
    });
    expect(read.panel, WorkbenchPanel.sourceControl);
    expect(read.commitsOpen, isTrue);
  });

  test('the side panel gives way before the terminals', () {
    const layout = WorkbenchLayout(panelWidth: 5000);
    final wide = layout.fit(1600);
    expect(
      1600 - wide.sidebar - wide.panel - AleraWebTokens.railWidth,
      AleraWebTokens.centerMinWidth,
    );
    expect(layout.fit(600).panel, AleraWebTokens.panelMinWidth);
    const hidden = WorkbenchLayout(
      sidebarCollapsed: true,
      panelCollapsed: true,
    );
    expect(hidden.fit(1600), (sidebar: 0.0, panel: 0.0));
  });

  test('the palette finds words in any order, titles first', () {
    PaletteEntry entry(String title, [String detail = '']) => .new(
      title: title,
      detail: detail,
      icon: LucideIcons.terminal,
      onSelected: () {},
    );
    final entries = [
      entry('Workspace', 'Split view'),
      entry('Split Right'),
      entry('Close Tab'),
    ];
    List<String> found(String query) => [
      for (final entry in matchingEntries(entries, query)) entry.title,
    ];
    expect(found('split'), ['Split Right', 'Workspace']);
    expect(found('  right SPLIT '), ['Split Right']);
    expect(found(''), hasLength(3));
    expect(found('nothing'), isEmpty);
  });

  test('a clone gets the name of its repository', () {
    expect(repositoryFolderName('https://example.test/team/app.git'), 'app');
    expect(repositoryFolderName('git@example.test:team/app.git'), 'app');
    expect(repositoryFolderName('https://example.test/team/app/'), 'app');
    expect(repositoryFolderName(''), isNull);
  });

  test('ages are short', () {
    final now = DateTime(2026, 12, 27, 12);
    String age(Duration ago) =>
        ageLabel(now.subtract(ago).microsecondsSinceEpoch, now);
    expect(age(const Duration(seconds: 20)), 'now');
    expect(age(const Duration(minutes: 5)), '5m');
    expect(age(const Duration(hours: 3)), '3h');
    expect(age(const Duration(days: 2)), '2d');
  });

  test('a typed path must stay in the workspace', () {
    expect(isSafeWorkspacePath('folder/name.txt'), isTrue);
    for (final path in ['', '../a', '/a', 'a//b', 'a/', r'a\b']) {
      expect(isSafeWorkspacePath(path), isFalse, reason: path);
    }
    expect(splitPath('a/b/c.txt'), ('a/b', 'c.txt'));
    expect(splitPath('c.txt'), ('', 'c.txt'));
  });

  test('pictures are recognized by their name', () {
    expect(isPicture('a/Logo.PNG'), isTrue);
    expect(isPicture('a/png'), isFalse);
  });
}
