import 'package:material_ui/material_ui.dart';
import 'package:mobile_scanner/mobile_scanner.dart';

import 'localizations.dart';
import 'wifi_sync.dart';

class WifiPairingScanner extends StatefulWidget {
  const WifiPairingScanner({super.key});

  @override
  State<WifiPairingScanner> createState() => _WifiPairingScannerState();
}

class _WifiPairingScannerState extends State<WifiPairingScanner> {
  final camera = MobileScannerController(formats: [BarcodeFormat.qrCode]);
  bool leaving = false;

  @override
  void dispose() {
    camera.dispose();
    super.dispose();
  }

  void detect(BarcodeCapture capture) {
    if (leaving || !mounted) return;
    for (final barcode in capture.barcodes) {
      final text = barcode.rawValue;
      final pairing = text == null ? null : WifiPairingCode.parse(text);
      if (pairing != null) {
        leaving = true;
        Navigator.pop(context, pairing);
        return;
      }
    }
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: const LocalizedText('Scan desktop QR code')),
    body: SafeArea(
      child: Column(
        children: [
          const Padding(
            padding: EdgeInsets.all(16),
            child: LocalizedText(
              'In Jolly Budget on your computer, choose File → Pair with mobile over Wi-Fi.',
            ),
          ),
          Expanded(
            child: MobileScanner(
              controller: camera,
              onDetect: detect,
              errorBuilder: (_, _) => const Center(
                child: Padding(
                  padding: EdgeInsets.all(16),
                  child: LocalizedText(
                    'Camera unavailable. Allow camera access to scan the pairing code.',
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    ),
  );
}
