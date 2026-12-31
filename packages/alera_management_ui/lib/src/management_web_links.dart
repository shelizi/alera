import 'package:flutter/widgets.dart';

/// Lets the links to web pages inside [child] be opened, which starts with a
/// choice of where. Without it they stay text, as on phones and in browsers.
class ManagementWebLinks extends InheritedWidget {
  const ManagementWebLinks({
    super.key,
    required this.onOpen,
    required super.child,
  });

  /// Gets the address and where on the screen it was chosen.
  final void Function(String address, Offset at) onOpen;

  static bool offeredTo(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<ManagementWebLinks>() != null;

  static void open(BuildContext context, String address, Offset at) => context
      .getInheritedWidgetOfExactType<ManagementWebLinks>()
      ?.onOpen(address, at);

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
