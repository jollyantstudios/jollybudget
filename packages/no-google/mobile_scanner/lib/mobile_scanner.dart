import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

/// The code types the app asks for.
enum BarcodeFormat { qrCode }

class Barcode {
  const Barcode({this.rawValue});

  final String? rawValue;
}

class BarcodeCapture {
  const BarcodeCapture({this.barcodes = const []});

  final List<Barcode> barcodes;
}

/// The camera could not be used, for example without permission.
class MobileScannerException implements Exception {
  const MobileScannerException();
}

/// Kept so the app's code is the same with either scanner: the view below
/// starts and stops the camera itself.
class MobileScannerController {
  MobileScannerController({this.formats = const []});

  final List<BarcodeFormat> formats;

  Future<void> dispose() async {}
}

/// A camera preview that reports each QR code it reads.
class MobileScanner extends StatefulWidget {
  const MobileScanner({
    super.key,
    this.controller,
    this.onDetect,
    this.errorBuilder,
  });

  final MobileScannerController? controller;
  final void Function(BarcodeCapture barcodes)? onDetect;
  final Widget Function(BuildContext, MobileScannerException)? errorBuilder;

  @override
  State<MobileScanner> createState() => _MobileScannerState();
}

class _MobileScannerState extends State<MobileScanner>
    with WidgetsBindingObserver {
  static const _viewType = 'com.jollyant.qrscanner/view';

  MethodChannel? _channel;
  bool _failed = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _channel?.setMethodCallHandler(null);
    super.dispose();
  }

  /// Another app may need the camera while this one is in the background.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) _send('start');
    if (state == AppLifecycleState.paused) _send('stop');
  }

  void _send(String method) {
    final channel = _channel;
    if (channel != null && !_failed) {
      unawaited(channel.invokeMethod<void>(method));
    }
  }

  void _connect(int id) {
    if (!mounted) return;
    _channel = MethodChannel('$_viewType/$id')..setMethodCallHandler(_receive);
    _send('start');
  }

  Future<void> _receive(MethodCall call) async {
    if (!mounted) return;
    switch (call.method) {
      case 'code':
        widget.onDetect?.call(
          BarcodeCapture(
            barcodes: [Barcode(rawValue: call.arguments as String?)],
          ),
        );
      case 'failed':
        setState(() => _failed = true);
    }
  }

  @override
  Widget build(BuildContext context) => _failed
      ? widget.errorBuilder?.call(context, const MobileScannerException()) ??
            const SizedBox.shrink()
      : AndroidView(viewType: _viewType, onPlatformViewCreated: _connect);
}
