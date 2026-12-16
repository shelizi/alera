import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/design_system/forms/alera_search_field.dart';
import 'package:alera_mobile/src/features/runtime/domain/mobile_language_navigation.dart';
import 'package:flutter/material.dart';

class MobileLanguageNavigationSheet extends StatefulWidget {
  const MobileLanguageNavigationSheet({
    super.key,
    required this.kind,
    required this.result,
  });

  final MobileLanguageNavigationKind kind;
  final MobileLanguageNavigationResult result;

  @override
  State<MobileLanguageNavigationSheet> createState() =>
      _MobileLanguageNavigationSheetState();
}

class _MobileLanguageNavigationSheetState
    extends State<MobileLanguageNavigationSheet> {
  final _filter = TextEditingController();

  @override
  void dispose() {
    _filter.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final keyboard = MediaQuery.viewInsetsOf(context).bottom;
    final term = _filter.text.trim().toLowerCase();
    final result = widget.result;
    final locations = result.locations
        .where((item) => item.relativePath.toLowerCase().contains(term))
        .toList(growable: false);
    return Padding(
      padding: EdgeInsets.only(bottom: keyboard),
      child: SafeArea(
        child: FractionallySizedBox(
          heightFactor: keyboard > 0 ? 1 : .8,
          child: CustomScrollView(
            keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
            slivers: [
              SliverToBoxAdapter(
                child: Padding(
                  padding: AleraTokens.contentPadding,
                  child: Row(
                    children: [
                      Expanded(
                        child: Text(
                          mobileText(context, widget.kind.label),
                          style: Theme.of(context).textTheme.titleLarge,
                        ),
                      ),
                      IconButton(
                        tooltip: mobileText(context, 'Close language results'),
                        icon: const Icon(Icons.close),
                        onPressed: () => Navigator.pop(context),
                      ),
                    ],
                  ),
                ),
              ),
              SliverToBoxAdapter(
                child: Padding(
                  padding: AleraTokens.contentPadding,
                  child: AleraSearchField(
                    controller: _filter,
                    hintText: mobileText(context, 'Filter result paths'),
                    onChanged: (_) => setState(() {}),
                  ),
                ),
              ),
              SliverToBoxAdapter(
                child: Padding(
                  padding: AleraTokens.contentPadding,
                  child: Text(
                    [
                      mobileText(context, '{count} of {total} locations', {
                        'count': locations.length,
                        'total': result.locations.length,
                      }),
                      if (result.incomplete)
                        mobileText(context, 'Partial results'),
                      if (result.rejected > 0)
                        mobileText(context, '{count} rejected', {
                          'count': result.rejected,
                        }),
                    ].join(' · '),
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ),
              ),
              if (locations.isEmpty)
                const SliverFillRemaining(
                  hasScrollBody: false,
                  child: Center(child: MobileText('No matching locations.')),
                )
              else
                SliverList.builder(
                  itemCount: locations.length,
                  itemBuilder: (context, index) {
                    final item = locations[index];
                    return ListTile(
                      key: ValueKey(('language-location', index)),
                      leading: const Icon(Icons.code),
                      title: Text(item.relativePath),
                      subtitle: Text(
                        mobileText(context, 'Line {line}, column {column}', {
                          'line': item.line + 1,
                          'column': item.character + 1,
                        }),
                      ),
                      onTap: () => Navigator.pop(context, item),
                    );
                  },
                ),
            ],
          ),
        ),
      ),
    );
  }
}
