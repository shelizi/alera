part of 'alera_shell_page.dart';

class const _WorkspaceBranchSection({required final String title})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Padding(
      key: ValueKey<String>('workspace-branch-section:$title'),
      padding: const EdgeInsets.only(
        left: AleraTokens.space4,
        top: AleraTokens.space4,
        bottom: AleraTokens.space2,
      ),
      child: Text(
        context.tr(title),
        maxLines: 1,
        overflow: .ellipsis,
        style: Theme.of(context).textTheme.labelSmall
            ?.copyWith(color: AleraTokens.foregroundMuted, fontWeight: .w700),
      ),
    );
  }
}
