import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:flutter/material.dart';

/// A fixed, horizontally scrollable path gives the phone a direct route to
/// every ancestor without consuming the list's scroll position.
class MobileDirectoryBreadcrumb extends StatelessWidget {
  const MobileDirectoryBreadcrumb({
    super.key,
    required this.directory,
    required this.onNavigate,
  });

  final String directory;
  final ValueChanged<String> onNavigate;

  @override
  Widget build(BuildContext context) {
    final parts = directory.isEmpty ? <String>[] : directory.split('/');
    final paths = <String>[''];
    for (final part in parts) {
      paths.add(paths.last.isEmpty ? part : '${paths.last}/$part');
    }
    return Align(
      alignment: Alignment.centerLeft,
      child: SingleChildScrollView(
        key: ValueKey(directory),
        scrollDirection: Axis.horizontal,
        reverse: true,
        padding: const EdgeInsets.symmetric(horizontal: AleraTokens.space8),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            for (var i = 0; i < paths.length; i++) ...[
              if (i > 0)
                const Icon(Icons.chevron_right, size: AleraTokens.space16),
              if (i == paths.length - 1)
                Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: AleraTokens.space12,
                    vertical: AleraTokens.space8,
                  ),
                  child: Tooltip(
                    message: paths[i].isEmpty ? '/' : '/${paths[i]}',
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(
                        maxWidth: AleraTokens.tabTitleMaxWidthEditor,
                      ),
                      child: Text(
                        i == 0 ? mobileText(context, 'Root') : parts[i - 1],
                        overflow: TextOverflow.ellipsis,
                        style: Theme.of(context).textTheme.labelLarge,
                      ),
                    ),
                  ),
                )
              else
                TextButton(
                  key: ValueKey('mobile-folder-ancestor-${paths[i]}'),
                  style: TextButton.styleFrom(
                    minimumSize: const Size(
                      AleraTokens.minTapTarget,
                      AleraTokens.minTapTarget,
                    ),
                    padding: const EdgeInsets.symmetric(
                      horizontal: AleraTokens.space8,
                    ),
                  ),
                  onPressed: () => onNavigate(paths[i]),
                  child: Tooltip(
                    message: paths[i].isEmpty ? '/' : '/${paths[i]}',
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(
                        maxWidth: AleraTokens.tabTitleMaxWidthEditor,
                      ),
                      child: Text(
                        i == 0 ? mobileText(context, 'Root') : parts[i - 1],
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                  ),
                ),
            ],
          ],
        ),
      ),
    );
  }
}
