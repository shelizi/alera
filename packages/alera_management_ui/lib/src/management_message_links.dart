import 'package:alera_management/alera_management.dart';
import 'package:flutter/widgets.dart';

import 'management_colors.dart';

/// What a Bot writes as the target of a link to a message of the group chat,
/// in front of its ID.
const _scheme = 'alera-message:';
final _id = RegExp(r'^[A-Za-z0-9-]{1,64}$');

/// The message [link] leads to, or null when it leads elsewhere.
String? managementLinkedMessage(String? link) {
  if (link == null || !link.startsWith(_scheme)) return null;
  final id = link.substring(_scheme.length);
  return _id.hasMatch(id) ? id : null;
}

/// What a link says about the message it leads to, after its words.
(String, Color?)? managementCitationState(ManagementRoomCitationState? state) =>
    switch (state) {
      null => null,
      ManagementRoomCitationState.asks => (
        'Waiting for Your Answer',
        ManagementColors.waiting,
      ),
      ManagementRoomCitationState.reported => (
        'Waiting for You to Mark as Done',
        ManagementColors.waiting,
      ),
      ManagementRoomCitationState.checking => (
        'Waiting for the Lead to Check',
        null,
      ),
      ManagementRoomCitationState.gone => ('No Longer There', null),
    };

/// Lets the links to messages inside [child] be opened. All other links of an
/// Agent stay text.
class ManagementMessageLinks extends InheritedWidget {
  const ManagementMessageLinks({
    super.key,
    required this.onOpen,
    required super.child,
  });

  /// Null where the group chat is out of reach.
  final ValueChanged<String>? onOpen;

  static bool offeredTo(BuildContext context) =>
      context
          .dependOnInheritedWidgetOfExactType<ManagementMessageLinks>()
          ?.onOpen !=
      null;

  static void open(BuildContext context, String id) => context
      .getInheritedWidgetOfExactType<ManagementMessageLinks>()
      ?.onOpen
      ?.call(id);

  @override
  bool updateShouldNotify(ManagementMessageLinks oldWidget) =>
      (onOpen == null) != (oldWidget.onOpen == null);
}
