import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:flutter/widgets.dart';

const List<String> _reasons = <String>[
  'Worktree has uncommitted or untracked files ({count}). Commit or discard them, then remove it again.',
  'Worktree is locked by Git',
  'This worktree has no branch to delete',
  'Branch "{branch}" is the default branch of the project and cannot be deleted. Keep it, then remove the worktree again.',
  'Branch "{branch}" is also used by another worktree ({path}). Keep it, then remove the worktree again.',
  'The worktree folder is removed, but branch "{branch}" has changed and was kept. Remove the worktree again.',
  'The worktree folder is removed, but branch "{branch}" could not be deleted. Remove the worktree again',
];
final RegExp _placeholder = RegExp(r'\{(\w+)\}');
final List<(String, RegExp)> _patterns = <(String, RegExp)>[
  for (final reason in _reasons)
    (
      reason,
      RegExp(
        reason.splitMapJoin(
          _placeholder,
          onMatch: (match) => '(?<${match.group(1)}>.+?)',
          onNonMatch: RegExp.escape,
        ),
      ),
    ),
];

/// The runtime explains in English why it did not remove a worktree. Anything
/// but the reasons known here is shown as it came.
String workspaceRemovalErrorText(BuildContext context, Object error) =>
    _patterns.fold(
      error.toString(),
      (text, entry) => text.replaceAllMapped(entry.$2, (match) {
        final values = match as RegExpMatch;
        return mobileText(context, entry.$1, <String, Object?>{
          for (final name in values.groupNames) name: values.namedGroup(name),
        });
      }),
    );
