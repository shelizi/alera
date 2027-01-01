import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';

import 'management_colors.dart';

/// Lets the links to web pages inside [child] be opened. The app decides how:
/// the desktop asks where, a phone and a browser open them at once. Without it
/// they stay text.
class ManagementWebLinks extends InheritedWidget {
  const ManagementWebLinks({
    super.key,
    required this.onOpen,
    required super.child,
  });

  /// Gets the address and where on the screen it was chosen. Null keeps the
  /// addresses inside [child] text, whatever is offered around it.
  final void Function(String address, Offset at)? onOpen;

  /// [child] without links to web pages when [outside] wrote it.
  static Widget unlinked(bool outside, Widget child) =>
      outside ? ManagementWebLinks(onOpen: null, child: child) : child;

  static bool offeredTo(BuildContext context) =>
      context
          .dependOnInheritedWidgetOfExactType<ManagementWebLinks>()
          ?.onOpen !=
      null;

  static void open(BuildContext context, String address, Offset at) => context
      .getInheritedWidgetOfExactType<ManagementWebLinks>()
      ?.onOpen
      ?.call(address, at);

  /// Offers in a dialog what [from] offers, because a dialog is not below it.
  static Widget Function(Widget child) carriedFrom(BuildContext from) {
    final links = from.getInheritedWidgetOfExactType<ManagementWebLinks>();
    return (child) => links == null
        ? child
        : ManagementWebLinks(onOpen: links.onOpen, child: child);
  }

  @override
  bool updateShouldNotify(ManagementWebLinks oldWidget) => false;
}

/// Whether [link] leads to a web page and to nothing else.
bool managementIsWebLink(String link) {
  final uri = Uri.tryParse(link);
  return uri != null &&
      (uri.isScheme('http') || uri.isScheme('https')) &&
      uri.host.isNotEmpty &&
      uri.userInfo.isEmpty;
}

/// How the address of a web page begins in words.
const managementWebAddressStart = 'https?://';

final _start = RegExp(managementWebAddressStart, caseSensitive: false);
final _asciiWord = RegExp('[A-Za-z0-9]');

/// White space, marks that never belong to an address, and the scripts and
/// full-width signs that stand beside one without a space. The surrogates are
/// rare ideographs and emoji.
final _outside = RegExp(
  r'[\s\x00-\x20\x7f<>"`|\\\u2000-\u206f\u2e80-\u9fff\ua960-\ua97f'
  r'\uac00-\ud7ff\ud800-\udfff\uf900-\ufaff\ufe10-\ufe1f\ufe30-\ufe6f'
  r'\uff00-\uffef]',
);

/// What ends a sentence or opens a bracket after an address, not the address.
const _trailing = '?!.,:;*_~\'([';

/// The address of a web page that begins at [start] of [words]. Null when none
/// begins there. A bracket that was opened before it ends it.
String? managementWebAddressAt(String words, int start) {
  final scheme = _start.matchAsPrefix(words, start);
  if (scheme == null || start > 0 && _asciiWord.hasMatch(words[start - 1])) {
    return null;
  }
  var end = scheme.end;
  var round = 0;
  var square = 0;
  for (; end < words.length; end++) {
    final sign = words[end];
    if (sign == '(') round++;
    if (sign == '[') square++;
    if (sign == ')' && --round < 0 || sign == ']' && --square < 0) break;
    if (_outside.hasMatch(sign)) break;
  }
  while (end > scheme.end && _trailing.contains(words[end - 1])) {
    end--;
  }
  final address = words.substring(start, end);
  return managementIsWebLink(address) ? address : null;
}

/// [words] in pieces, and whether each is the address of a web page.
List<(String, bool)> managementWebAddresses(String words) {
  final pieces = <(String, bool)>[];
  var plain = 0;
  for (final match in _start.allMatches(words)) {
    if (match.start < plain) continue;
    final address = managementWebAddressAt(words, match.start);
    if (address == null) continue;
    if (match.start > plain) {
      pieces.add((words.substring(plain, match.start), false));
    }
    pieces.add((address, true));
    plain = match.start + address.length;
  }
  if (plain < words.length) pieces.add((words.substring(plain), false));
  return pieces;
}

/// Whether [label] already says all of where [target] leads.
bool managementNamesTarget(String label, String target) {
  if (label == target || 'mailto:$label' == target) return true;
  final named = Uri.tryParse(label);
  return named != null && named.toString() == Uri.tryParse(target)?.toString();
}

/// Draws web pages as links, for one state that draws them.
class ManagementWebLinkSpans {
  /// Kept between drawings: a new one would end what is selected.
  final _taps = <String, TapGestureRecognizer>{};

  /// Null where nothing can open [address].
  TapGestureRecognizer? tap(BuildContext context, String address) =>
      managementIsWebLink(address) && ManagementWebLinks.offeredTo(context)
      ? _taps.putIfAbsent(
          address,
          () => TapGestureRecognizer()
            ..onTapUp = (tap) {
              if (!context.mounted) return;
              ManagementWebLinks.open(context, address, tap.globalPosition);
            },
        )
      : null;

  /// [words] without Markdown. [plain] draws what is not an address.
  TextSpan span(
    BuildContext context,
    String words,
    TextStyle? style, {
    InlineSpan Function(String words)? plain,
  }) {
    final other = plain ?? (words) => TextSpan(text: words);
    if (!ManagementWebLinks.offeredTo(context)) {
      return TextSpan(style: style, children: [other(words)]);
    }
    return TextSpan(
      style: style,
      children: [
        for (final (piece, isAddress) in managementWebAddresses(words))
          if (isAddress)
            TextSpan(
              text: piece,
              style: const TextStyle(
                color: ManagementColors.link,
                decoration: TextDecoration.underline,
                decorationColor: ManagementColors.link,
              ),
              mouseCursor: SystemMouseCursors.click,
              recognizer: tap(context, piece),
            )
          else
            other(piece),
      ],
    );
  }

  void dispose() {
    for (final tap in _taps.values) {
      tap.dispose();
    }
    _taps.clear();
  }
}

/// Words without Markdown that can be selected and whose addresses are links.
class ManagementSelectableWords extends StatefulWidget {
  const ManagementSelectableWords(
    this.text, {
    super.key,
    this.style,
    this.maxLines,
    this.scrollPhysics,
  });
  final String text;
  final TextStyle? style;
  final int? maxLines;
  final ScrollPhysics? scrollPhysics;

  @override
  State<ManagementSelectableWords> createState() =>
      _ManagementSelectableWordsState();
}

class _ManagementSelectableWordsState extends State<ManagementSelectableWords> {
  final _web = ManagementWebLinkSpans();

  @override
  void dispose() {
    _web.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => SelectableText.rich(
    _web.span(context, widget.text, null),
    maxLines: widget.maxLines,
    scrollPhysics: widget.scrollPhysics,
    style: widget.style,
  );
}
