import 'package:flutter/material.dart';

import 'management_localizations.dart';
import 'management_transcript_line.dart';

/// Whose chat this is, as far as the surrounding app knows.
class ManagementChatIdentity {
  const ManagementChatIdentity({
    required this.name,
    this.purpose = '',
    this.picture,
    this.home = false,
  });
  final String name;
  final String purpose;

  /// Draws the picture at the asked size.
  final Widget Function(double size)? picture;

  /// The Home Chat carries the name of the Bot, other chats have a title.
  final bool home;

  Widget avatar(double size) =>
      picture?.call(size) ?? Icon(Icons.smart_toy_outlined, size: size * 0.6);
}

/// Stands in the middle of a chat in which nothing was said yet.
class ManagementEmptyChat extends StatelessWidget {
  const ManagementEmptyChat({super.key, this.identity});
  final ManagementChatIdentity? identity;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final identity = this.identity;
    final purpose = identity?.purpose.trim().split(RegExp(r'\n\s*\n')).first;
    return Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(24),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 384),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              identity?.avatar(56) ??
                  Container(
                    width: 48,
                    height: 48,
                    decoration: BoxDecoration(
                      color: colors.surfaceContainerHighest,
                      shape: BoxShape.circle,
                    ),
                    child: Icon(
                      Icons.chat_bubble_outline,
                      size: 22,
                      color: colors.onSurfaceVariant,
                    ),
                  ),
              const SizedBox(height: 12),
              if (identity != null) ...[
                ManagementText(
                  'Start a chat with {name}',
                  values: {'name': identity.name},
                  textAlign: TextAlign.center,
                  style: managementBody(context)
                      .copyWith(fontWeight: FontWeight.w500),
                ),
                const SizedBox(height: 4),
              ],
              Text(
                purpose != null && purpose.isNotEmpty
                    ? purpose
                    : identity != null
                    ? managementText(
                        context,
                        'Ask {name} anything. It remembers what matters across chats.',
                        {'name': identity.name},
                      )
                    : managementText(
                        context,
                        'Ask about projects, Agents, settings, or opening a Terminal.',
                      ),
                maxLines: 3,
                overflow: TextOverflow.ellipsis,
                textAlign: TextAlign.center,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: colors.onSurfaceVariant,
                  height: 16 / 12,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// The name of the Bot, floating over its Home Chat.
class ManagementChatPill extends StatelessWidget {
  const ManagementChatPill({super.key, required this.identity});
  final ManagementChatIdentity identity;

  @override
  Widget build(BuildContext context) => Container(
    height: 32,
    padding: const EdgeInsets.fromLTRB(4, 4, 12, 4),
    decoration: BoxDecoration(
      color: Theme.of(context).colorScheme.secondaryContainer,
      borderRadius: BorderRadius.circular(16),
      border: Border.all(color: Theme.of(context).colorScheme.outlineVariant),
    ),
    child: Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        ClipOval(
          child: SizedBox.square(
            dimension: 24,
            child: Center(child: identity.avatar(24)),
          ),
        ),
        const SizedBox(width: 6),
        ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 200),
          child: Text(
            identity.name,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: Theme.of(context).textTheme.titleMedium,
          ),
        ),
      ],
    ),
  );
}
