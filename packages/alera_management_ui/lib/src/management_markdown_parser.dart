import 'package:markdown/markdown.dart' as md;

import 'management_markdown_emphasis.dart';
import 'management_web_links.dart';

/// The usual syntax of GitHub, except that an address in the words is found by
/// [managementWebAddressAt]. The syntax of the package wants a space before it
/// and takes the Chinese words and signs behind it as a part.
final _syntax = md.ExtensionSet(
  md.ExtensionSet.gitHubFlavored.blockSyntaxes,
  List.unmodifiable([
    // Ahead of the usual ones for the same characters.
    ...managementCjkEmphasisSyntaxes,
    for (final syntax in md.ExtensionSet.gitHubFlavored.inlineSyntaxes)
      if (syntax is! md.AutolinkExtensionSyntax) syntax,
    _WebAddressSyntax(),
  ]),
);

List<md.Node> parseManagementMarkdown(String source) => md.Document(
  extensionSet: _syntax,
  encodeHtml: false,
).parseLines(source.split('\n'));

class _WebAddressSyntax extends md.InlineSyntax {
  _WebAddressSyntax() : super(managementWebAddressStart, caseSensitive: false);

  @override
  bool tryMatch(md.InlineParser parser, [int? startMatchPos]) {
    final address = managementWebAddressAt(
      parser.source,
      startMatchPos ?? parser.pos,
    );
    if (address == null) return false;
    parser
      ..writeText()
      ..addNode(md.Element.text('a', address)..attributes['href'] = address)
      ..consume(address.length);
    return true;
  }

  // Everything is done above.
  @override
  bool onMatch(md.InlineParser parser, Match match) => false;
}
