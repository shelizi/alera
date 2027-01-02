import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/app/share_sheet_anchor.dart';
import 'package:alera_mobile/src/app/theme/alera_tokens.dart';
import 'package:alera_mobile/src/core/logging/mobile_logger.dart';
import 'package:flutter/material.dart';
import 'package:share_plus/share_plus.dart';

/// Device-local diagnostics: export the log files and control crash reporting.
///
/// Logs stay on the phone and are shared explicitly by the user, rather than
/// uploaded to the runtime: a phone reporting a problem is usually a phone that
/// cannot reach its host.
class const DiagnosticsScreen({super.key}) extends StatefulWidget {
  @override
  State<DiagnosticsScreen> createState() => _DiagnosticsScreenState();
}

class _DiagnosticsScreenState extends State<DiagnosticsScreen> {
  bool _exporting = false;

  Future<void> _exportLogs() async {
    if (_exporting) {
      return;
    }
    setState(() => _exporting = true);
    try {
      await MobileLogger.flush();
      final files = MobileLogger.logFiles();
      if (files.isEmpty) {
        if (mounted) {
          ScaffoldMessenger.of(context).showSnackBar(
            const SnackBar(content: MobileText('No logs recorded yet.')),
          );
        }
        return;
      }
      await SharePlus.instance.share(
        ShareParams(
          files: <XFile>[for (final file in files) XFile(file.path)],
          subject: 'Alera Mobile Logs',
          sharePositionOrigin: shareSheetAnchor(),
        ),
      );
    } on Object catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: MobileText(
              'Could not export logs: {error}',
              values: {'error': error},
            ),
          ),
        );
      }
    } finally {
      if (mounted) {
        setState(() => _exporting = false);
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Scaffold(
      appBar: AppBar(title: const MobileText('Diagnostics')),
      body: SafeArea(
        child: ListView(
          padding: AleraTokens.pagePadding,
          children: <Widget>[
            MobileText('Logs', style: theme.textTheme.titleMedium),
            const SizedBox(height: AleraTokens.spaceSm),
            Card(
              child: ListTile(
                leading: const Icon(Icons.description_outlined),
                title: const MobileText('Export Logs'),
                subtitle: const MobileText(
                  'Share the log files kept on this phone. Tokens are masked before anything is written.',
                ),
                trailing: _exporting
                    ? const SizedBox(
                        height: 16,
                        width: 16,
                        child: CircularProgressIndicator(strokeWidth: 2),
                      )
                    : null,
                onTap: _exportLogs,
              ),
            ),
            const SizedBox(height: AleraTokens.spaceXl),
            MobileText('Crash Reports', style: theme.textTheme.titleMedium),
            const SizedBox(height: AleraTokens.spaceSm),
            const Card(
              child: SwitchListTile(
                value: false,
                onChanged: null,
                title: MobileText('Send Crash Reports'),
                subtitle: MobileText(
                  'Disabled by local-only privacy policy. Logs stay on this phone.',
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
