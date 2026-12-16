import 'package:alera_mobile/src/app/localization/mobile_localizations.dart';
import 'package:alera_mobile/src/features/runtime/application/host_connection_controller.dart';
import 'package:alera_mobile/src/features/runtime/infra/mobile_runtime_client.dart';
import 'package:alera_mobile/src/features/workbench/presentation/mobile_git_patch_view.dart';
import 'package:alera_mobile/src/features/workbench/presentation/workspace_file_picker_sheet.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

/// A branch picker and immutable, reviewed branch comparison. The right side
/// is the saved working-directory file, never the staged blob or an editor draft.
class WorkspaceGitFileCompareScreen extends ConsumerStatefulWidget {
  const WorkspaceGitFileCompareScreen({
    super.key,
    required this.hostId,
    required this.workspaceId,
    required this.relativePath,
  });
  final String hostId;
  final String workspaceId;
  final String relativePath;
  @override
  ConsumerState<WorkspaceGitFileCompareScreen> createState() =>
      _WorkspaceGitFileCompareScreenState();
}

class _WorkspaceGitFileCompareScreenState
    extends ConsumerState<WorkspaceGitFileCompareScreen> {
  final _query = TextEditingController();
  MobileRuntimeClient? _source;
  MobileGitFileCompareCatalog? _catalog;
  bool _busy = true;
  String? _error;
  int _generation = 0;

  MobileRuntimeClient? _currentSource() {
    final state = ref.read(hostConnectionControllerProvider(widget.hostId));
    return state is AsyncData && !state.isLoading ? state.value : null;
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _load();
    });
  }

  @override
  void dispose() {
    _generation++;
    _query.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    final generation = ++_generation;
    setState(() {
      _busy = true;
      _catalog = null;
      _error = null;
    });
    try {
      final source = await ref.read(
        hostConnectionControllerProvider(widget.hostId).future,
      );
      if (!mounted ||
          generation != _generation ||
          !identical(_currentSource(), source)) {
        return;
      }
      _source = source;
      if (!source.supportsWorkspaceGitFileCompare) {
        throw UnsupportedError('Host update required');
      }
      final catalog = await source.loadWorkspaceGitFileCompareBranches(
        widget.workspaceId,
        relativePath: widget.relativePath,
      );
      if (!mounted ||
          generation != _generation ||
          !identical(_currentSource(), source)) {
        return;
      }
      if (catalog.workspaceId != widget.workspaceId ||
          catalog.relativePath != widget.relativePath) {
        throw StateError('Branch catalog identity changed.');
      }
      setState(() => _catalog = catalog);
    } on Object {
      if (mounted && generation == _generation) {
        setState(
          () => _error = 'Unable to load branches. Check the Host and refresh.',
        );
      }
    } finally {
      if (mounted && generation == _generation) setState(() => _busy = false);
    }
  }

  Future<void> _select(MobileGitFileCompareBranch branch) async {
    final source = _source;
    final catalog = _catalog;
    if (_busy ||
        catalog == null ||
        source == null ||
        !identical(_currentSource(), source) ||
        !catalog.contains(branch)) {
      return;
    }
    FocusManager.instance.primaryFocus?.unfocus();
    await Navigator.of(context).push<void>(
      MaterialPageRoute<void>(
        builder: (_) => _FileCompareResultScreen(
          hostId: widget.hostId,
          source: source,
          catalog: catalog,
          branch: branch,
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final provider = hostConnectionControllerProvider(widget.hostId);
    final connection = ref.watch(provider);
    ref.listen(provider, (_, next) {
      final client = next is AsyncData && !next.isLoading ? next.value : null;
      if (_source != null && !identical(client, _source)) {
        _generation++;
        _source = null;
        _catalog = null;
        _busy = false;
        _error = 'Host connection changed. Refresh branches.';
      }
    });
    final catalog = _catalog;
    final query = _query.text.trim().toLowerCase();
    final branches =
        catalog?.branches
            .where((b) => b.name.toLowerCase().contains(query))
            .toList() ??
        [];
    return Scaffold(
      appBar: AppBar(
        title: const MobileText('Compare with branch'),
        actions: [
          IconButton(
            tooltip: mobileText(context, 'Refresh branches'),
            onPressed: _busy ? null : _load,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(12, 8, 12, 8),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    widget.relativePath,
                    maxLines: 3,
                    overflow: TextOverflow.ellipsis,
                  ),
                  const MobileText('Branch version → saved working file'),
                  const MobileText(
                    'Remote branches use locally known tips; no fetch.',
                  ),
                  const SizedBox(height: 8),
                  TextField(
                    controller: _query,
                    onChanged: (_) => setState(() {}),
                    decoration: InputDecoration(
                      prefixIcon: const Icon(Icons.search),
                      hintText: mobileText(context, 'Search branches'),
                      isDense: true,
                    ),
                  ),
                ],
              ),
            ),
            const Divider(height: 1),
            if (_busy || connection.isLoading)
              const LinearProgressIndicator(minHeight: 2),
            Expanded(
              child: catalog == null
                  ? Center(
                      child: Padding(
                        padding: const EdgeInsets.all(16),
                        child: _busy || connection.isLoading
                            ? const CircularProgressIndicator()
                            : Column(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  MobileText(_error ?? 'No branch catalog.'),
                                  TextButton(
                                    onPressed: _load,
                                    child: const MobileText('Retry'),
                                  ),
                                ],
                              ),
                      ),
                    )
                  : branches.isEmpty
                  ? const Center(child: MobileText('No matching branches.'))
                  : ListView.builder(
                      itemCount: branches.length,
                      itemBuilder: (context, index) {
                        final branch = branches[index];
                        final current =
                            !branch.remote &&
                            branch.name == catalog.currentBranch;
                        return ListTile(
                          key: ValueKey(
                            'file-compare-${branch.remote}-${branch.name}',
                          ),
                          leading: Icon(
                            branch.remote
                                ? Icons.cloud_outlined
                                : Icons.account_tree_outlined,
                          ),
                          title: Text(
                            branch.name,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                          ),
                          subtitle: Text(
                            '${branch.remote
                                ? mobileText(context, 'Remote tracking')
                                : current
                                ? mobileText(context, 'Current branch')
                                : mobileText(context, 'Local branch')} · ${branch.commitId.substring(0, 8)}',
                          ),
                          trailing: const Icon(Icons.chevron_right),
                          onTap: () => _select(branch),
                        );
                      },
                    ),
            ),
          ],
        ),
      ),
    );
  }
}

class _FileCompareResultScreen extends ConsumerStatefulWidget {
  const _FileCompareResultScreen({
    required this.hostId,
    required this.source,
    required this.catalog,
    required this.branch,
  });
  final String hostId;
  final MobileRuntimeClient source;
  final MobileGitFileCompareCatalog catalog;
  final MobileGitFileCompareBranch branch;
  @override
  ConsumerState<_FileCompareResultScreen> createState() =>
      _FileCompareResultScreenState();
}

class _FileCompareResultScreenState
    extends ConsumerState<_FileCompareResultScreen> {
  bool _fullContext = false;
  late Future<MobileGitFileComparison> _result;
  bool _current() {
    final connection = ref.read(
      hostConnectionControllerProvider(widget.hostId),
    );
    return mounted &&
        connection is AsyncData &&
        !connection.isLoading &&
        identical(connection.value, widget.source);
  }

  @override
  void initState() {
    super.initState();
    _result = _load();
  }

  Future<MobileGitFileComparison> _load() {
    final full = _fullContext;
    final result = () async {
      if (!_current()) throw StateError('Host connection changed.');
      final value = await widget.source.compareWorkspaceGitFile(
        widget.catalog,
        widget.branch,
        fullContext: full,
      );
      if (!_current() ||
          value.catalog.workspaceId != widget.catalog.workspaceId ||
          value.catalog.instanceId != widget.catalog.instanceId ||
          value.catalog.relativePath != widget.catalog.relativePath ||
          !value.branch.matches(widget.branch) ||
          value.fullContext != full) {
        throw StateError('File comparison identity changed.');
      }
      return value;
    }();
    result.then<void>((_) {}, onError: (Object _, StackTrace _) {});
    return result;
  }

  void _reload(bool full) {
    if (!_current()) return;
    setState(() {
      _fullContext = full;
      _result = _load();
    });
  }

  @override
  Widget build(BuildContext context) {
    final connection = ref.watch(
      hostConnectionControllerProvider(widget.hostId),
    );
    final valid =
        connection is AsyncData &&
        !connection.isLoading &&
        identical(connection.value, widget.source);
    return Scaffold(
      appBar: AppBar(
        title: Text(
          mobileText(context, 'Compare: {file}', {
            'file': workspaceFileBaseName(widget.catalog.relativePath),
          }),
          overflow: TextOverflow.ellipsis,
        ),
        actions: [
          IconButton(
            tooltip: _fullContext
                ? mobileText(context, 'Show patch context')
                : mobileText(context, 'Show full file'),
            onPressed: valid ? () => _reload(!_fullContext) : null,
            icon: Icon(_fullContext ? Icons.unfold_less : Icons.unfold_more),
          ),
          IconButton(
            tooltip: mobileText(context, 'Refresh comparison'),
            onPressed: valid ? () => _reload(_fullContext) : null,
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: SafeArea(
        child: !valid
            ? const Center(
                child: MobileText(
                  'Host connection changed. Return to branches.',
                ),
              )
            : FutureBuilder<MobileGitFileComparison>(
                future: _result,
                builder: (context, snapshot) {
                  if (snapshot.connectionState != ConnectionState.done) {
                    return const Center(child: CircularProgressIndicator());
                  }
                  if (snapshot.hasError || snapshot.data == null) {
                    return Center(
                      child: Padding(
                        padding: const EdgeInsets.all(16),
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            const MobileText(
                              'Comparison unavailable. The branch may have changed, or the file is not supported. Return to branches to refresh the selection.',
                            ),
                            TextButton(
                              onPressed: () => Navigator.of(context).pop(),
                              child: const MobileText('Back to branches'),
                            ),
                          ],
                        ),
                      ),
                    );
                  }
                  final result = snapshot.data!;
                  return Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      Padding(
                        padding: const EdgeInsets.fromLTRB(12, 6, 12, 6),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              widget.branch.name,
                              maxLines: 2,
                              overflow: TextOverflow.ellipsis,
                            ),
                            InkWell(
                              onTap: () => Clipboard.setData(
                                ClipboardData(text: widget.branch.commitId),
                              ),
                              child: Text(
                                mobileText(
                                  context,
                                  '{id} · {branch} · saved file',
                                  {
                                    'id': widget.branch.commitId.substring(
                                      0,
                                      8,
                                    ),
                                    'branch': widget.branch.remote
                                        ? mobileText(context, 'Remote tracking')
                                        : mobileText(context, 'Local branch'),
                                  },
                                ),
                                style: Theme.of(context).textTheme.labelMedium,
                              ),
                            ),
                            Text(
                              result.status.label,
                              style: Theme.of(context).textTheme.labelLarge,
                            ),
                            const MobileText(
                              '− Branch version   + Working file',
                            ),
                          ],
                        ),
                      ),
                      const Divider(height: 1),
                      Expanded(
                        child: MobileGitPatchView(
                          key: ValueKey(_fullContext),
                          patch: result.patch,
                          truncated: result.truncated,
                          fullContext: result.fullContext,
                          emptyMessage: result.status.label,
                        ),
                      ),
                    ],
                  );
                },
              ),
      ),
    );
  }
}
