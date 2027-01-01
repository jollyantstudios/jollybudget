import 'package:material_ui/material_ui.dart';

import 'localizations.dart';

/// Asks before throwing away unsaved edits. Returns true only when the user
/// chooses Discard; dismissing the dialog keeps editing.
Future<bool> confirmDiscard(BuildContext context, String title) async =>
    await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: LocalizedText(title),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const LocalizedText('Keep editing'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const LocalizedText('Discard'),
          ),
        ],
      ),
    ) ??
    false;
