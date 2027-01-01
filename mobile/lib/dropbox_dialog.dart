import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'dropbox_sync.dart';
import 'localizations.dart';

typedef DropboxRequest = Future<DropboxSession> Function();

class DropboxConnectDialog extends StatefulWidget {
  const DropboxConnectDialog({super.key});

  @override
  State<DropboxConnectDialog> createState() => _DropboxConnectDialogState();
}

class _DropboxConnectDialogState extends State<DropboxConnectDialog> {
  static const configuredAppKey = String.fromEnvironment(
    'DROPBOX_APP_KEY',
    defaultValue: 'e0lm9kguxkvgu86',
  );
  static const _links = MethodChannel('com.jollyant.jollybudget/dropbox');
  String appKey = configuredAppKey;
  String code = '';
  final codeController = TextEditingController();

  Future<void> _pasteCode() async {
    final copiedCode = (await Clipboard.getData(Clipboard.kTextPlain))?.text
        ?.trim();
    if (!mounted || copiedCode == null || copiedCode.isEmpty) return;
    codeController.text = copiedCode;
    setState(() => code = copiedCode);
  }

  HttpServer? callbackServer;
  Timer? callbackExpiry;

  void _stopCallback() {
    callbackExpiry?.cancel();
    final active = callbackServer;
    callbackServer = null;
    if (active != null) unawaited(active.close(force: true));
  }

  @override
  void dispose() {
    _stopCallback();
    codeController.dispose();
    super.dispose();
  }

  Future<void> _authorize({bool manual = false}) async {
    if (opening) return;
    _stopCallback();
    codeController.clear();
    setState(() {
      opening = true;
      code = '';
      copied = false;
    });
    var flow = DropboxAuthorization(appKey);
    if (!manual && (Platform.isAndroid || Platform.isIOS)) {
      final redirect = DropboxAuthorization.mobileRedirect;
      try {
        final server = await HttpServer.bind(
          InternetAddress.loopbackIPv4,
          redirect.port,
        );
        if (!mounted) {
          await server.close(force: true);
          return;
        }
        flow = DropboxAuthorization(appKey, redirectUri: redirect);
        final callbackFlow = flow;
        callbackServer = server;
        callbackExpiry = Timer(const Duration(minutes: 5), () {
          _stopCallback();
          if (mounted) setState(() => launchFailed = true);
        });
        server.listen((request) async {
          final result =
              request.method == 'GET' &&
                  request.headers.host == redirect.host &&
                  request.headers.port == redirect.port
              ? callbackFlow.callbackCode(request.uri)
              : null;
          if (result == null || !identical(server, callbackServer)) {
            request.response.statusCode = HttpStatus.badRequest;
            await request.response.close();
            return;
          }
          request.response.headers.set(
            HttpHeaders.cacheControlHeader,
            'no-store',
          );
          request.response.headers.set('Referrer-Policy', 'no-referrer');
          request.response.headers.contentType = ContentType.text;
          request.response.write(
            'Authorization received. Return to Jolly Budget to continue.',
          );
          await request.response.close();
          if (mounted &&
              identical(server, callbackServer) &&
              identical(authorization, callbackFlow)) {
            callbackExpiry?.cancel();
            callbackServer = null;
            unawaited(server.close());
            Navigator.pop<DropboxRequest>(
              context,
              () => callbackFlow.exchange(result),
            );
          }
        });
      } on SocketException {
        // Use the manual code flow if the callback port is unavailable.
      }
    }
    if (!mounted) return;
    setState(() => authorization = flow);
    await _openAuthorization();
  }

  bool copied = false;
  DropboxAuthorization? authorization;

  bool opening = false;
  bool launchFailed = false;

  Future<void> _openAuthorization() async {
    final flow = authorization!;
    setState(() {
      authorization = flow;
      opening = true;
      launchFailed = false;
    });
    var opened = false;
    try {
      opened =
          await _links.invokeMethod<bool>(
            'openAuthorization',
            flow.url.toString(),
          ) ??
          false;
    } on PlatformException {
      // The copy action remains available if no external handler opens the URL.
    } on MissingPluginException {
      // Unsupported platforms can still copy the link.
    } finally {
      if (mounted) {
        setState(() {
          opening = false;
          launchFailed = !opened;
        });
      }
    }
  }

  Future<void> _authorizeOnAndroid() async {
    final key = appKey;
    setState(() {
      opening = true;
      launchFailed = false;
    });
    try {
      final credential = await _links.invokeMapMethod<String, dynamic>(
        'authorizeDropbox',
        {'appKey': key, 'scopes': DropboxAuthorization.scopes},
      );
      if (!mounted) return;
      if (credential != null) {
        final session = DropboxSession.fromNative(credential, key);
        Navigator.pop<DropboxRequest>(context, () async => session);
      } else {
        setState(() => launchFailed = true);
      }
    } on PlatformException {
      if (mounted) setState(() => launchFailed = true);
    } on MissingPluginException {
      if (mounted) setState(() => launchFailed = true);
    } on DropboxAuthorizationRequired {
      if (mounted) setState(() => launchFailed = true);
    } finally {
      if (mounted) setState(() => opening = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final flow = authorization;
    return AlertDialog(
      title: const LocalizedText('Dropbox Sync'),
      content: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            const LocalizedText(
              'Download a budget from Dropbox. Phone edits stay in the local queue.',
            ),
            if (flow == null && launchFailed)
              LocalizedText(
                Platform.isAndroid
                    ? 'Dropbox did not return to Jolly Budget. Allow your browser to open links in apps, or use a manual authorization code.'
                    : 'Could not link your Dropbox account.',
              ),
            if (flow == null && configuredAppKey.isEmpty)
              TextFormField(
                initialValue: appKey,
                onChanged: (value) => setState(() => appKey = value.trim()),
                autocorrect: false,
                decoration: InputDecoration(
                  labelText: localized(context, 'Dropbox app key'),
                ),
              ),
            if (flow != null) ...[
              const SizedBox(height: 12),
              LocalizedText(
                flow.redirectUri == null
                    ? 'After authorizing in Dropbox, return here and paste the code Dropbox displays.'
                    : 'Finish authorizing in Dropbox, then return to Jolly Budget.',
              ),
              if (flow.redirectUri != null)
                TextButton(
                  onPressed: opening ? null : () => _authorize(manual: true),
                  child: const LocalizedText('Use a manual authorization code'),
                ),
              if (launchFailed)
                const LocalizedText(
                  'Could not open Dropbox. Copy the authorization link and open it in your browser.',
                ),
              TextButton(
                onPressed: opening
                    ? null
                    : () => _authorize(manual: flow.redirectUri == null),
                child: const LocalizedText('Open Dropbox again'),
              ),
              TextButton(
                onPressed: () async {
                  await Clipboard.setData(
                    ClipboardData(text: flow.url.toString()),
                  );
                  if (mounted) setState(() => copied = true);
                },
                child: LocalizedText(
                  copied
                      ? 'Authorization link copied'
                      : 'Copy authorization link',
                ),
              ),
              if (flow.redirectUri == null) ...[
                TextButton(
                  onPressed: _pasteCode,
                  child: const LocalizedText('Paste authorization code'),
                ),
                TextField(
                  controller: codeController,
                  autocorrect: false,
                  obscureText: true,
                  onChanged: (value) => setState(() => code = value.trim()),
                  decoration: InputDecoration(
                    labelText: localized(context, 'Authorization code'),
                  ),
                ),
              ],
            ],
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const LocalizedText('Cancel'),
        ),
        if (flow == null)
          FilledButton(
            onPressed: appKey.isNotEmpty && !opening
                ? (Platform.isAndroid
                      ? _authorizeOnAndroid
                      : () => _authorize(manual: true))
                : null,
            child: const LocalizedText('Authorize Dropbox'),
          ),
        if (flow == null && Platform.isAndroid)
          TextButton(
            onPressed: appKey.isNotEmpty && !opening
                ? () => _authorize(manual: true)
                : null,
            child: const LocalizedText('Use a manual authorization code'),
          ),
        if (flow == null && Platform.isIOS)
          TextButton(
            onPressed: appKey.isNotEmpty && !opening ? _authorize : null,
            child: const LocalizedText('Try automatic authorization'),
          ),
        if (flow != null && flow.redirectUri == null)
          FilledButton(
            onPressed: code.isNotEmpty
                ? () {
                    final submitted = code;
                    Navigator.pop<DropboxRequest>(
                      context,
                      () => flow.exchange(submitted),
                    );
                  }
                : null,
            child: const LocalizedText('Link Account'),
          ),
      ],
    );
  }
}
