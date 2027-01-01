import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'appearance.dart';
import 'layout.dart';
import 'localizations.dart';
import 'phone_style.dart';

class EntryChooser extends StatelessWidget {
  const EntryChooser({
    super.key,
    required this.label,
    required this.value,
    required this.options,
    required this.onChanged,
    this.asRow = false,
    this.group,
    this.balances,
    this.formatAmount,
  });

  final String label;
  final String? value;
  final Map<String?, String> options;
  final ValueChanged<String?> onChanged;

  /// Whether to look like a row of the phone's entry form.
  final bool asRow;

  /// The heading an option belongs under in the phone's list, if any.
  final String? Function(String?)? group;

  /// Amounts to show beside the options, worked out when the list opens.
  final Map<String?, int> Function()? balances;
  final String Function(int)? formatAmount;

  Widget _phoneOption(
    BuildContext context,
    List<MapEntry<String?, String>> choices,
    int index,
    Map<String?, int> amounts,
  ) {
    final option = choices[index];
    final colors = Theme.of(context).colorScheme;
    final heading = group?.call(option.key);
    final amount = amounts[option.key];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        if (heading != null &&
            (index == 0 || heading != group!(choices[index - 1].key)))
          SectionHeading(heading),
        ListTile(
          contentPadding: const EdgeInsets.symmetric(horizontal: 20),
          minTileHeight: 56,
          title: Text(option.value, style: const TextStyle(fontSize: 18)),
          selected: option.key == value,
          trailing: amount != null
              ? Text(
                  formatAmount!(amount),
                  style: TextStyle(
                    fontSize: 18,
                    fontWeight: FontWeight.w700,
                    fontFeatures: const [FontFeature.tabularFigures()],
                    color: BudgetAppearance.amount(colors, amount),
                  ),
                )
              : option.key == value
              ? const Icon(Icons.check)
              : null,
          onTap: () => Navigator.pop(context, (id: option.key)),
        ),
        const Divider(height: 1, indent: 16, endIndent: 16),
      ],
    );
  }

  @override
  Widget build(BuildContext context) => asRow
      ? FieldRow(
          label: label,
          value:
              options[value] ??
              localizedMessage(context, 'Choose {0}', [label]),
          placeholder: value == null,
          onTap: () => _open(context),
        )
      : InkWell(
          onTap: () => _open(context),
          child: InputDecorator(
            decoration: InputDecoration(
              labelText: label,
              suffixIcon: const Icon(Icons.chevron_right),
            ),
            child: Text(
              options[value] ??
                  localizedMessage(context, 'Choose {0}', [label]),
              overflow: TextOverflow.ellipsis,
            ),
          ),
        );

  Future<void> _open(BuildContext context) async {
    var query = '';
    Map<String?, int>? amounts;
    final selected = await showDialog<({String? id})>(
      context: context,
      // On a phone the list is a page, with a bar behind the status icons.
      useSafeArea: MediaQuery.sizeOf(context).width >= AppLayout.mediumWindow,
      builder: (context) => StatefulBuilder(
        builder: (context, setState) {
          final choices = options.entries
              .where((option) => option.value.toLowerCase().contains(query))
              .toList();
          final phone =
              MediaQuery.sizeOf(context).width < AppLayout.mediumWindow;
          final hint = localizedMessage(context, 'Search {0}', [label]);
          void search(String text) =>
              setState(() => query = text.trim().toLowerCase());
          final shown = phone && balances != null
              ? amounts ??= balances!()
              : const <String?, int>{};
          final content = CallbackShortcuts(
            bindings: {
              const SingleActivator(LogicalKeyboardKey.escape): () =>
                  Navigator.pop(context),
            },
            child: Column(
              children: [
                if (phone)
                  SearchBand(
                    hint: hint,
                    // Grouped lists are for browsing first.
                    autofocus: group == null,
                    onChanged: search,
                  )
                else
                  TextField(
                    autofocus: true,
                    decoration: InputDecoration(
                      prefixIcon: const Icon(Icons.search),
                      hintText: hint,
                    ),
                    onChanged: search,
                  ),
                Expanded(
                  child: choices.isEmpty
                      ? const Center(child: LocalizedText('No matches'))
                      : ListView.builder(
                          itemCount: choices.length,
                          itemBuilder: (context, index) {
                            if (phone) {
                              return _phoneOption(
                                context,
                                choices,
                                index,
                                shown,
                              );
                            }
                            final option = choices[index];
                            return ListTile(
                              title: Text(option.value),
                              selected: option.key == value,
                              trailing: option.key == value
                                  ? const Icon(Icons.check)
                                  : null,
                              onTap: () =>
                                  Navigator.pop(context, (id: option.key)),
                            );
                          },
                        ),
                ),
              ],
            ),
          );
          final cancel = TextButton(
            onPressed: () => Navigator.pop(context),
            child: const LocalizedText('Cancel'),
          );
          if (phone) {
            return Dialog.fullscreen(
              child: Scaffold(
                appBar: AppBar(title: Text(label), titleSpacing: 0),
                body: SafeArea(top: false, child: content),
              ),
            );
          }
          return AlertDialog(
            title: Text(label),
            content: SizedBox(width: 340, height: 320, child: content),
            actions: [cancel],
          );
        },
      ),
    );
    if (selected != null && context.mounted) onChanged(selected.id);
  }
}
