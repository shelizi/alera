import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_outline.dart';
import 'package:alera_mobile/src/features/workbench/application/mobile_workspace_syntax.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

class MobileWorkspaceOutlineSheet extends StatefulWidget {
  const MobileWorkspaceOutlineSheet({super.key, required this.request});

  final MobileSyntaxRequest request;

  @override
  State<MobileWorkspaceOutlineSheet> createState() =>
      _MobileWorkspaceOutlineSheetState();
}

class _MobileWorkspaceOutlineSheetState
    extends State<MobileWorkspaceOutlineSheet> {
  late final Future<MobileOutlineResult> _result;
  final _query = TextEditingController();

  @override
  void initState() {
    super.initState();
    _result = compute(buildMobileWorkspaceOutline, widget.request);
  }

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final keyboard = MediaQuery.viewInsetsOf(context).bottom;
    return Padding(
      padding: EdgeInsets.only(bottom: keyboard),
      child: SafeArea(
        child: FractionallySizedBox(
          heightFactor: keyboard > 0 ? 1 : .8,
          child: FutureBuilder<MobileOutlineResult>(
            future: _result,
            builder: (context, snapshot) {
              final result = snapshot.data;
              final query = _query.text.trim().toLowerCase();
              final rows =
                  result?.symbols
                      .where(
                        (symbol) =>
                            symbol.name.toLowerCase().contains(query) ||
                            symbol.kind.toLowerCase().contains(query),
                      )
                      .toList() ??
                  const <MobileOutlineSymbol>[];
              final message = snapshot.hasError
                  ? 'Could not read local outline.'
                  : result?.tooLarge == true
                  ? 'Draft is too large for local outline.'
                  : result == null
                  ? null
                  : rows.isEmpty
                  ? (query.isEmpty
                        ? 'No local declarations found.'
                        : 'No matching symbols.')
                  : null;
              return CustomScrollView(
                keyboardDismissBehavior:
                    ScrollViewKeyboardDismissBehavior.onDrag,
                slivers: [
                  SliverToBoxAdapter(
                    child: Padding(
                      padding: const EdgeInsets.fromLTRB(16, 8, 8, 4),
                      child: Row(
                        children: [
                          Expanded(
                            child: MobileText(
                              'Local outline',
                              style: Theme.of(context).textTheme.titleLarge,
                            ),
                          ),
                          IconButton(
                            tooltip: mobileText(context, 'Close outline'),
                            icon: const Icon(Icons.close),
                            onPressed: () => Navigator.pop(context),
                          ),
                        ],
                      ),
                    ),
                  ),
                  const SliverToBoxAdapter(
                    child: Padding(
                      padding: EdgeInsets.symmetric(
                        horizontal: 16,
                        vertical: 4,
                      ),
                      child: MobileText(
                        'Approximate declarations in this draft, not LSP symbols.',
                      ),
                    ),
                  ),
                  SliverToBoxAdapter(
                    child: Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 16,
                        vertical: 8,
                      ),
                      child: AleraSearchField(
                        controller: _query,
                        hintText: mobileText(context, 'Filter symbols'),
                        onChanged: (_) => setState(() {}),
                      ),
                    ),
                  ),
                  if (message != null || result == null)
                    SliverFillRemaining(
                      hasScrollBody: false,
                      child: Center(
                        child: message == null
                            ? const CircularProgressIndicator()
                            : Padding(
                                padding: const EdgeInsets.all(12),
                                child: MobileText(
                                  message,
                                  textAlign: TextAlign.center,
                                ),
                              ),
                      ),
                    )
                  else ...[
                    SliverToBoxAdapter(
                      child: Padding(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 16,
                          vertical: 4,
                        ),
                        child: Text(
                          mobileText(
                            context,
                            result.limited
                                ? '{count} symbols · First 1,000 only'
                                : '{count} symbols',
                            {'count': rows.length},
                          ),
                        ),
                      ),
                    ),
                    SliverList.builder(
                      itemCount: rows.length,
                      itemBuilder: (context, i) {
                        final symbol = rows[i];
                        return ListTile(
                          key: ValueKey('outline-symbol-${symbol.offset}'),
                          dense: true,
                          leading: Icon(
                            symbol.kind == 'heading' ? Icons.title : Icons.code,
                          ),
                          title: Text(
                            symbol.name,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                          subtitle: Text(
                            mobileText(context, '{kind} · Line {line}', {
                              'kind': symbol.kind == 'heading'
                                  ? mobileText(context, 'heading')
                                  : symbol.kind,
                              'line': symbol.line,
                            }),
                          ),
                          onTap: () => Navigator.pop(context, symbol),
                        );
                      },
                    ),
                  ],
                ],
              );
            },
          ),
        ),
      ),
    );
  }
}
