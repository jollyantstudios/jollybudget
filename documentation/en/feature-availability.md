# Feature availability

Desktop covers macOS, Windows and Linux unless a row names a platform. Mobile covers Android, iPhone and iPad. Availability also depends on how a mobile budget was opened. The release workflow exports a signed iOS build when Apple signing is configured. Availability of a signed iPhone or iPad release is separate from the features described here.

| Task | Desktop | Mobile | `jb-cli` CLI |
| --- | --- | --- | --- |
| Create or open a budget | Yes | Yes, including local snapshots | Yes, using a package path |
| Restore a ZIP | Yes | Yes | Yes |
| Save and load named budget versions | Save a version and load it into the current budget | Save a version and open it as a separate copy | Use a backup ZIP |
| Change allocations and cover overspending | Budget view | Writable linked cloud budget or ZIP editor | Yes |
| Enter transactions, splits or transfers | Yes | Yes, with offline queue | Yes |
| Edit an existing transaction | Register | Writable linked cloud budget or ZIP editor, with field restrictions | Yes |
| Reconcile against a statement | Yes | Review clearing status | Yes |
| Import OFX, QFX, QIF or CSV | Yes | Use desktop or CLI | Yes |
| View scheduled transactions | Yes | Yes | Yes |
| Create or edit schedules | Yes | Use desktop or CLI | Yes |
| Enter scheduled transactions due | Yes | Writable linked cloud budget or ZIP editor | Yes |
| Generate reports | Interactive charts and tables | Category activity and register filters | CSV and JSON |
| Wi-Fi | QR or manual | Scan desktop QR or show IP and passcode | Manual IP and passcode |
| Dropbox | Local Dropbox folder or API sign-in | Linked sync | Manual API sync |
| Google Drive | API sign-in | Android | Manual API sync |
| Yandex Disk | API sign-in | Android, iPhone and iPad | Manual API sync |
| iCloud Drive | macOS | iPhone and iPad builds with iCloud support | Use a locally available package path |
| Recovery copy to another cloud provider | Export a backup ZIP and store it separately | Recovery file with the snapshot and queue where available | Back up to ZIP |
