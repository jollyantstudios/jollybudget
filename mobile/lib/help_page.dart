import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'localizations.dart';

class HelpTile extends StatelessWidget {
  const HelpTile({super.key});

  @override
  Widget build(BuildContext context) => ListTile(
    leading: const Icon(Icons.help_outline),
    title: const LocalizedText('User Guide (English)'),
    onTap: () =>
        Navigator.of(context)
            .push(MaterialPageRoute<void>(builder: (_) => const _HelpPage())),
  );
}

class _HelpPage extends StatefulWidget {
  const _HelpPage();

  @override
  State<_HelpPage> createState() => _HelpPageState();
}

class _HelpPageState extends State<_HelpPage> {
  static final _origin = Uri.parse('https://help.jollybudget.invalid/');
  static const _home = 'en/index.html';
  final _history = <String>[_home];
  late final WebViewController _webView;
  Map<String, String>? _pages;
  bool _failed = false;

  @override
  void initState() {
    super.initState();
    _webView = WebViewController();
    _initialize();
  }

  Future<void> _initialize() async {
    try {
      final source = await rootBundle.loadString('assets/help.json');
      final pages = (jsonDecode(source) as Map<String, dynamic>)
          .cast<String, String>();
      if (!mounted) return;
      await _webView.setJavaScriptMode(JavaScriptMode.disabled);
      await _webView.setNavigationDelegate(
        NavigationDelegate(
          onNavigationRequest: (request) {
            final uri = Uri.tryParse(request.url);
            if (uri != null &&
                uri.scheme == _origin.scheme &&
                uri.host == _origin.host &&
                !uri.hasPort &&
                uri.pathSegments.isNotEmpty) {
              final topic = uri.pathSegments.join('/');
              if (pages.containsKey(topic) && topic != _history.last) {
                setState(() => _history.add(topic));
                _load(topic, pages);
              }
            }
            return NavigationDecision.prevent;
          },
        ),
      );
      await _load(_home, pages);
      if (mounted) setState(() => _pages = pages);
    } catch (_) {
      if (mounted) setState(() => _failed = true);
    }
  }

  Future<void> _load(String topic, Map<String, String> pages) async {
    try {
      await _webView.loadHtmlString(
        pages[topic]!,
        baseUrl: _origin.resolve(topic).toString(),
      );
    } catch (_) {
      if (mounted) setState(() => _failed = true);
    }
  }

  void _previousTopic() {
    setState(_history.removeLast);
    _load(_history.last, _pages!);
  }

  @override
  Widget build(BuildContext context) => PopScope<void>(
    canPop: _history.length == 1,
    onPopInvokedWithResult: (didPop, _) {
      if (!didPop && _history.length > 1) _previousTopic();
    },
    child: Scaffold(
      appBar: AppBar(
        title: const LocalizedText('User Guide (English)'),
        actions: [
          if (_history.length > 1)
            IconButton(
              icon: const Icon(Icons.arrow_back),
              tooltip: localized(context, 'Previous topic'),
              onPressed: _previousTopic,
            ),
        ],
      ),
      body: _failed
          ? const Center(child: LocalizedText('Could not open the user guide.'))
          : _pages == null
          ? const Center(child: CircularProgressIndicator())
          : WebViewWidget(controller: _webView),
    ),
  );
}
