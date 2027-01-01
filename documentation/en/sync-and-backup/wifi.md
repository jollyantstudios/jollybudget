# Sync over Wi-Fi

Connect both devices to the same trusted Wi-Fi network and open the matching budget on desktop. Keep the mobile app in the foreground until the exchange finishes. If the Apple mobile app asks for Local Network access, allow it to reach the computer.

> **Woz says:** Wi-Fi sync is like passing notes across the table. We both have to be in the same room, and I wait for the reply before I leave.

![Android Wi-Fi Sync screen with Scan desktop QR code and Start pairing buttons.](../../assets/screenshots/en/android/wifi-pairing.png)

## Scan a desktop QR code

1. In Jolly Budget Desktop, choose **File → Pair with mobile over Wi-Fi…**.
2. On mobile, open **Wi-Fi Sync → Scan desktop QR code** and point the camera at the live code. Allow camera access if prompted.
3. Wait for the desktop snapshot and check that the queued transactions appear in the desktop register. Generate a new code if it expires.

![Desktop Wi-Fi Sync dialog with Scan QR code above the manual phone IP address and passcode fields. The live code and network address are hidden.](../../assets/screenshots/en/desktop/wifi-pairing.png)

## Enter the IP address and passcode

1. On mobile, open **Wi-Fi Sync** and tap **Start pairing**. Leave the displayed IP address and case-sensitive passcode visible.
2. In Jolly Budget Desktop’s Wi-Fi dialog, choose **Enter details manually**, fill in both values and choose **Sync now**. In YNAB 4, use **File → Sync with Mobile Device** with the same phone details.
3. Check the last successful sync and compare the registers on both devices.

For the CLI, run `jb-cli wifi-sync "path/to/My Budget.ynab4" PHONE_IP` and enter the passcode when prompted.

## If an exchange is interrupted

A transaction can reach the desktop before the phone receives the new snapshot. If mobile shows entries awaiting confirmation, check the desktop register before making changes under **Review sent transactions**. See [troubleshooting](../troubleshooting/overview.md).
