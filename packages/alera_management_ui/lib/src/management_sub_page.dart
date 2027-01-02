import 'package:flutter/material.dart';

import 'management_localizations.dart';

/// Narrower windows show a dialog on the whole screen.
bool managementFullScreen(BuildContext context) =>
    MediaQuery.sizeOf(context).width < 600;

/// A page above a dialog, which stays as it was underneath: the whole screen
/// on a phone, a wide window elsewhere.
class ManagementSubPage extends StatelessWidget {
  const ManagementSubPage({
    super.key,
    required this.title,
    required this.child,
    this.backKey,
  });

  /// A source string of the dictionary.
  final String title;
  final Widget child;
  final Key? backKey;

  @override
  Widget build(BuildContext context) {
    final page = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(4, 4, 16, 0),
          child: Row(
            children: [
              IconButton(
                key: backKey ?? const Key('management-sub-page-back'),
                tooltip: managementText(context, 'Back'),
                onPressed: () => Navigator.pop(context),
                icon: const Icon(Icons.arrow_back),
              ),
              Expanded(
                child: Semantics(
                  header: true,
                  child: ManagementText(
                    title,
                    style: Theme.of(context).textTheme.titleMedium,
                  ),
                ),
              ),
            ],
          ),
        ),
        Expanded(child: child),
      ],
    );
    return managementFullScreen(context)
        ? Dialog.fullscreen(child: SafeArea(child: page))
        : Dialog(
            child: SizedBox(
              width: 720,
              height: MediaQuery.sizeOf(context).height * 0.85,
              child: page,
            ),
          );
  }
}
