import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'layout.dart';
import 'localizations.dart';
import 'budget.dart';
import 'nearby_payees.dart';
import 'phone_style.dart';

class PayeePicker extends StatefulWidget {
  const PayeePicker({
    super.key,
    required this.budget,
    this.locations,
    required this.accountId,
    required this.initialName,
    this.transferAccounts = const {},
  });

  final Budget budget;
  final PayeeLocationStore? locations;
  final String accountId, initialName;

  /// Accounts to offer transfers to, by ID. Choosing one returns its ID as
  /// `transferTo` in place of a payee.
  final Map<String, String> transferAccounts;

  @override
  State<PayeePicker> createState() => _PayeePickerState();
}

class _PayeePickerState extends State<PayeePicker> {
  final search = TextEditingController();
  List<Json> nearby = [];
  String? message;
  bool locating = false;

  @override
  void dispose() {
    search.dispose();
    super.dispose();
  }

  Future<void> _locationAction({bool remember = false}) async {
    final locations = widget.locations;
    if (locations == null) return;
    final name = search.text.trim().isEmpty
        ? widget.initialName
        : search.text.trim();
    setState(() {
      locating = true;
      message = null;
    });
    try {
      final options = remember
          ? <Json>[]
          : await locations.payeesFor(widget.budget);
      if (!mounted) return;
      if (!remember &&
          !options.any((row) => (row['locations'] as List).isNotEmpty)) {
        setState(() => message = 'No saved payee locations for this budget.');
        return;
      }
      final position = await findPayeePosition();
      if (!mounted) return;
      if (remember) {
        await locations.remember((
          accountId: widget.accountId,
          name: name,
          latitude: position.latitude,
          longitude: position.longitude,
        ));
        if (mounted) {
          setState(
            () => message = localizedMessage(
              context,
              'Location saved for {0} on this device.',
              [name],
            ),
          );
        }
      } else {
        final matches = nearbyPayees(
          options,
          position.latitude,
          position.longitude,
        );
        setState(() {
          nearby = matches;
          message = matches.isEmpty ? 'No saved payees are nearby.' : null;
        });
      }
    } on FormatException catch (error) {
      if (mounted) setState(() => message = error.message);
    } catch (_) {
      if (mounted) {
        setState(
          () => message = 'Could not complete the location action. You can still choose or enter a payee.',
        );
      }
    } finally {
      if (mounted) setState(() => locating = false);
    }
  }

  void _choose(Json payee) => Navigator.pop(context, payee);

  Widget _option(
    String name,
    VoidCallback onTap, {
    IconData? icon,
    bool selected = false,
  }) => Column(
    mainAxisSize: MainAxisSize.min,
    children: [
      ListTile(
        contentPadding: const EdgeInsets.symmetric(horizontal: 20),
        minTileHeight: 56,
        leading: icon == null ? null : Icon(icon),
        title: Text(name, style: const TextStyle(fontSize: 18)),
        selected: selected,
        onTap: onTap,
      ),
      const Divider(height: 1, indent: 16, endIndent: 16),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final term = search.text.trim();
    final query = term.toLowerCase();
    final matches =
        widget.budget.sourcePayees.values
            .where(
              (row) =>
                  row['enabled'] != false &&
                  row['targetAccountId'] == null &&
                  (row['name'] as String).toLowerCase().contains(query),
            )
            .toList()
          ..sort(
            (a, b) => (a['name'] as String).toLowerCase().compareTo(
              (b['name'] as String).toLowerCase(),
            ),
          );
    final transfers = [
      for (final row in widget.transferAccounts.entries)
        if (localizedMessage(context, 'Transfer : {0}', [
          row.value,
        ]).toLowerCase().contains(query))
          row,
    ]..sort((a, b) => a.value.toLowerCase().compareTo(b.value.toLowerCase()));
    final closeMatches = nearby
        .where((row) => (row['name'] as String).toLowerCase().contains(query))
        .toList();
    final nearbyNames = closeMatches
        .map((row) => (row['name'] as String).toLowerCase())
        .toSet();
    final canCreate =
        term.isNotEmpty &&
        ![
          ...matches,
          ...closeMatches,
        ].any((row) => (row['name'] as String).toLowerCase() == query);

    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): () =>
            Navigator.pop(context),
      },
      child: Scaffold(
        appBar: AppBar(
          title: const LocalizedText('Choose payee'),
          titleSpacing: 0,
        ),
        body: SafeArea(
          child: Center(
            child: ConstrainedBox(
              constraints: const BoxConstraints(
                maxWidth: AppLayout.readableWidth,
              ),
              child: Column(
                children: [
                  SearchBand(
                    controller: search,
                    hint: localized(context, 'Search or enter a payee'),
                    onChanged: (_) => setState(() {}),
                  ),
                  if (widget.locations != null)
                    Wrap(
                      children: [
                        TextButton.icon(
                          onPressed: locating ? null : _locationAction,
                          icon: const Icon(Icons.location_on_outlined),
                          label: LocalizedText(
                            locating ? 'Getting location…' : 'Find nearby',
                          ),
                        ),
                        TextButton(
                          onPressed:
                              locating ||
                                  (term.isEmpty && widget.initialName.isEmpty)
                              ? null
                              : () => _locationAction(remember: true),
                          child: const LocalizedText('Save payee location'),
                        ),
                      ],
                    ),
                  if (message case final status?)
                    Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 16,
                        vertical: 8,
                      ),
                      child: LocalizedText(status),
                    ),
                  Expanded(
                    child: ListView(
                      children: [
                        if (term.isEmpty)
                          _option(
                            localized(context, 'No payee'),
                            () => _choose({'name': ''}),
                          ),
                        if (canCreate)
                          ListTile(
                            leading: const Icon(Icons.person_add_outlined),
                            title: Text(
                              localizedMessage(context, 'Use “{0}”', [term]),
                            ),
                            onTap: () => _choose({'name': term}),
                          ),
                        if (closeMatches.isNotEmpty)
                          SectionHeading(localized(context, 'Nearby payees')),
                        for (final row in closeMatches)
                          _option(
                            row['name'] as String,
                            () => _choose(row),
                            icon: Icons.near_me_outlined,
                          ),
                        if (transfers.isNotEmpty) ...[
                          SectionHeading(localized(context, 'Transfer to')),
                          for (final row in transfers)
                            _option(
                              localizedMessage(context, 'Transfer : {0}', [
                                row.value,
                              ]),
                              () => _choose({'transferTo': row.key}),
                            ),
                        ],
                        if (transfers.isNotEmpty && matches.isNotEmpty)
                          SectionHeading(localized(context, 'Payee')),
                        for (final row in matches)
                          if (!nearbyNames.contains(
                            (row['name'] as String).toLowerCase(),
                          ))
                            _option(
                              row['name'] as String,
                              () => _choose(row),
                              selected: row['name'] == widget.initialName,
                            ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
