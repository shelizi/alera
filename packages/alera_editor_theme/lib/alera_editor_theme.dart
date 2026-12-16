import 'package:flutter/painting.dart';
import 'package:re_highlight/styles/atom-one-dark.dart';
import 'package:re_highlight/styles/base16/dracula.dart' as base16;
import 'package:re_highlight/styles/github-dark-dimmed.dart';
import 'package:re_highlight/styles/github-dark.dart';
import 'package:re_highlight/styles/monokai.dart';
import 'package:re_highlight/styles/night-owl.dart';
import 'package:re_highlight/styles/nord.dart';
import 'package:re_highlight/styles/tokyo-night-dark.dart';
import 'package:re_highlight/styles/vs2015.dart';

abstract final class EditorSyntaxThemeNames {
  static const String alera = 'Alera';
  static const String githubDark = 'GitHub Dark';
  static const String githubDarkDimmed = 'GitHub Dark Dimmed';
  static const String vs2015 = 'VS2015';
  static const String atomOneDark = 'Atom One Dark';
  static const String nightOwl = 'Night Owl';
  static const String nord = 'Nord';
  static const String monokai = 'Monokai';
  static const String tokyoNightDark = 'Tokyo Night Dark';
  static const String dracula = 'Dracula';
}

class const EditorSyntaxThemeEntry({
  required final String name,
  required final Map<String, TextStyle> theme,
});

final List<EditorSyntaxThemeEntry> editorSyntaxThemeCatalog =
    List<EditorSyntaxThemeEntry>.unmodifiableOf(<EditorSyntaxThemeEntry>[
      const EditorSyntaxThemeEntry(
        name: EditorSyntaxThemeNames.alera,
        theme: _aleraEditorSyntaxTheme,
      ),
      EditorSyntaxThemeEntry(
        name: EditorSyntaxThemeNames.githubDark,
        theme: githubDarkTheme,
      ),
      EditorSyntaxThemeEntry(
        name: EditorSyntaxThemeNames.githubDarkDimmed,
        theme: githubDarkDimmedTheme,
      ),
      EditorSyntaxThemeEntry(
        name: EditorSyntaxThemeNames.vs2015,
        theme: vs2015Theme,
      ),
      EditorSyntaxThemeEntry(
        name: EditorSyntaxThemeNames.atomOneDark,
        theme: atomOneDarkTheme,
      ),
      EditorSyntaxThemeEntry(
        name: EditorSyntaxThemeNames.nightOwl,
        theme: nightOwlTheme,
      ),
      EditorSyntaxThemeEntry(
        name: EditorSyntaxThemeNames.nord,
        theme: nordTheme,
      ),
      EditorSyntaxThemeEntry(
        name: EditorSyntaxThemeNames.monokai,
        theme: monokaiTheme,
      ),
      EditorSyntaxThemeEntry(
        name: EditorSyntaxThemeNames.tokyoNightDark,
        theme: tokyoNightDarkTheme,
      ),
      EditorSyntaxThemeEntry(
        name: EditorSyntaxThemeNames.dracula,
        theme: base16.draculaTheme,
      ),
    ]);

final List<String> editorSyntaxThemeNames = List<String>.unmodifiableOf(
  editorSyntaxThemeCatalog.map((entry) => entry.name),
);

EditorSyntaxThemeEntry? editorSyntaxThemeEntryForName(String name) {
  final normalized = name.trim().toLowerCase();
  for (final entry in editorSyntaxThemeCatalog) {
    if (entry.name.toLowerCase() == normalized) {
      return entry;
    }
  }
  return null;
}

Map<String, TextStyle> editorSyntaxThemeForName(String name) {
  return editorSyntaxThemeEntryForName(name)?.theme ??
      editorSyntaxThemeCatalog.first.theme;
}

TextStyle editorSyntaxRootStyleForName(String name) {
  return editorSyntaxThemeForName(name)['root']!;
}

const Map<String, TextStyle> _aleraEditorSyntaxTheme = <String, TextStyle>{
  'root': TextStyle(
    color: Color(0xFFF5F5F5),
    backgroundColor: Color(0xFF101010),
  ),
  'keyword': TextStyle(color: Color(0xFFC792EA)),
  'meta-keyword': TextStyle(color: Color(0xFFC792EA)),
  'template-tag': TextStyle(color: Color(0xFFC792EA)),
  'operator': TextStyle(color: Color(0xFF89DDFF)),
  'function': TextStyle(color: Color(0xFF82AAFF)),
  'title': TextStyle(color: Color(0xFF82AAFF)),
  'title.function_': TextStyle(color: Color(0xFF82AAFF)),
  'string': TextStyle(color: Color(0xFF22C55E)),
  'meta-string': TextStyle(color: Color(0xFF22C55E)),
  'comment': TextStyle(color: Color(0xFF606060)),
  'quote': TextStyle(color: Color(0xFF606060)),
  'number': TextStyle(color: Color(0xFFF59E0B)),
  'literal': TextStyle(color: Color(0xFFFFCB6B)),
  'built_in': TextStyle(color: Color(0xFFFFCB6B)),
  'variable': TextStyle(color: Color(0xFFFFCC80)),
  'type': TextStyle(color: Color(0xFF89DDFF)),
  'title.class_': TextStyle(color: Color(0xFFFFCB6B)),
  'class-title': TextStyle(color: Color(0xFFFFCB6B)),
  'attr': TextStyle(color: Color(0xFFFFCB6B)),
  'attribute': TextStyle(color: Color(0xFFFFCB6B)),
  'meta': TextStyle(color: Color(0xFFA1A1A1)),
  'selector-tag': TextStyle(color: Color(0xFFC792EA)),
  'selector-class': TextStyle(color: Color(0xFFFFCB6B)),
  'selector-attr': TextStyle(color: Color(0xFFFFCB6B)),
  'selector-pseudo': TextStyle(color: Color(0xFF89DDFF)),
  'name': TextStyle(color: Color(0xFF82AAFF)),
  'subst': TextStyle(color: Color(0xFFF5F5F5)),
  'addition': TextStyle(color: Color(0xFF22C55E)),
  'deletion': TextStyle(color: Color(0xFFF87171)),
};
