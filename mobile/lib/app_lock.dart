import 'dart:async';
import 'dart:io';

import 'package:local_auth/local_auth.dart';
import 'package:material_ui/material_ui.dart';
import 'package:path_provider/path_provider.dart';

import 'localizations.dart';

class AppLock extends StatefulWidget {
  const AppLock({super.key, required this.child});

  final Widget child;

  static AppLockSettings settingsOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<AppLockSettings>()!;

  @override
  State<AppLock> createState() => _AppLockState();
}

class AppLockSettings extends InheritedWidget {
  const AppLockSettings({
    super.key,
    required this.enabled,
    required this.busy,
    required this.change,
    required super.child,
  });

  final bool enabled;
  final bool busy;
  final Future<String?> Function(bool) change;

  @override
  bool updateShouldNotify(AppLockSettings oldWidget) =>
      enabled != oldWidget.enabled || busy != oldWidget.busy;
}

class _AppLockState extends State<AppLock> with WidgetsBindingObserver {
  final authentication = LocalAuthentication();
  File? preference;
  bool enabled = false;
  bool locked = false;
  bool foreground = true;
  bool busy = false;
  String? error;

  @override
  void initState() {
    super.initState();
    final binding = WidgetsBinding.instance;
    binding.addObserver(this);
    foreground =
        binding.lifecycleState == AppLifecycleState.resumed ||
        binding.lifecycleState == null;
    unawaited(_load());
  }

  Future<void> _load() async {
    try {
      final directory = await getApplicationSupportDirectory();
      await directory.create(recursive: true);
      final flag = File('${directory.path}/app-lock');
      final configured = await flag.exists();
      if (!mounted) return;
      setState(() {
        preference = flag;
        enabled = configured;
        locked = configured;
        error = null;
      });
    } catch (_) {
      if (mounted) {
        setState(() => error = 'Could not read the app lock setting.');
      }
    }
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    setState(() {
      foreground = state == AppLifecycleState.resumed;
      if (enabled &&
          (state == AppLifecycleState.hidden ||
              state == AppLifecycleState.paused ||
              state == AppLifecycleState.detached)) {
        locked = true;
      }
    });
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  Future<String?> _authenticate(String reason) async {
    final prompt = localized(context, reason);
    try {
      if (!await authentication.isDeviceSupported()) {
        return 'Set up a screen lock in your device settings first.';
      }
      final verified = await authentication.authenticate(
        localizedReason: prompt,
        persistAcrossBackgrounding: true,
      );
      return verified ? null : 'Device authentication was canceled.';
    } on LocalAuthException catch (exception) {
      return switch (exception.code) {
        LocalAuthExceptionCode.userCanceled =>
          'Device authentication was canceled.',
        LocalAuthExceptionCode.noCredentialsSet =>
          'Set up a screen lock in your device settings first.',
        LocalAuthExceptionCode.temporaryLockout ||
        LocalAuthExceptionCode.biometricLockout =>
          'Unlock the phone with your device PIN or password, then try again.',
        _ =>
          mounted
              ? localizedMessage(
                  context,
                  'Device authentication could not finish ({0}). Try again.',
                  [exception.code.name],
                )
              : 'Device authentication could not finish (${exception.code.name}). Try again.',
      };
    }
  }

  Future<String?> _change(bool next) async {
    final file = preference;
    if (busy || file == null || enabled == next) return null;
    setState(() => busy = true);
    try {
      final failure = await _authenticate(
        next
            ? 'Verify your identity to enable app lock'
            : 'Verify your identity to turn off app lock',
      );
      if (!mounted || failure != null) return failure;
      if (next) {
        await file.create();
      } else {
        if (await file.exists()) await file.delete();
      }
      if (mounted) {
        setState(() {
          enabled = next;
          locked = false;
          error = null;
        });
      }
      return null;
    } on FileSystemException {
      return 'Could not save the app lock setting.';
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  Future<void> _unlock() async {
    if (busy || !foreground) return;
    setState(() {
      busy = true;
      error = null;
    });
    try {
      final failure = await _authenticate('Unlock Jolly Budget');
      if (!mounted) return;
      setState(() {
        // Android can report success while the system prompt still owns focus.
        // The foreground check in build keeps the cover up until the app resumes.
        locked = failure != null;
        error = failure;
      });
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final loading = preference == null;
    final cover = loading || (enabled && (locked || !foreground));
    return Stack(
      fit: StackFit.expand,
      children: [
        Offstage(
          offstage: cover,
          child: ExcludeFocus(
            excluding: cover,
            child: TickerMode(
              enabled: !cover,
              child: AppLockSettings(
                enabled: enabled,
                busy: busy,
                change: _change,
                child: widget.child,
              ),
            ),
          ),
        ),
        if (cover)
          Scaffold(
            body: SafeArea(
              child: Center(
                child: Padding(
                  padding: const EdgeInsets.all(24),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      if (loading && error == null || busy)
                        const CircularProgressIndicator()
                      else ...[
                        if (error case final message?) ...[
                          Text(
                            localized(context, message),
                            textAlign: TextAlign.center,
                          ),
                          const SizedBox(height: 12),
                        ],
                        FilledButton.icon(
                          onPressed: loading
                              ? _load
                              : foreground
                              ? _unlock
                              : null,
                          icon: Icon(
                            loading ? Icons.refresh : Icons.lock_outline,
                          ),
                          label: LocalizedText(
                            loading ? 'Try again' : 'Unlock Jolly Budget',
                          ),
                        ),
                      ],
                    ],
                  ),
                ),
              ),
            ),
          ),
      ],
    );
  }
}
