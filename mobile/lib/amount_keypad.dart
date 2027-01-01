import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import 'appearance.dart';
import 'localizations.dart';
import 'phone_style.dart';
import 'budget.dart';

class AmountField extends StatelessWidget {
  const AmountField({super.key, required this.controller});

  final TextEditingController controller;

  @override
  Widget build(BuildContext context) => TextFormField(
    controller: controller,
    readOnly: true,
    decoration: InputDecoration(
      labelText: localized(context, 'Amount'),
      suffixIcon: const Icon(Icons.dialpad),
    ),
    validator: (value) => (parseAmount(value ?? '') ?? 0) <= 0
        ? localized(context, 'Enter a positive amount.')
        : null,
    onTap: () async {
      final selected = await showDialog<int>(
        context: context,
        builder: (context) => AmountKeypad(initial: controller.text),
      );
      if (selected != null && context.mounted) {
        controller.text = money(selected);
      }
    },
  );
}

class AmountKeypad extends StatefulWidget {
  const AmountKeypad({super.key, required this.initial});

  final String initial;

  @override
  State<AmountKeypad> createState() => _AmountKeypadState();
}

class _AmountKeypadState extends State<AmountKeypad> {
  late String digits = widget.initial;
  late bool replaceOnInput = digits.isNotEmpty;

  void _press(String key) {
    if (key == '⌫') {
      if (digits.isNotEmpty) {
        setState(() {
          digits = digits.substring(0, digits.length - 1);
          replaceOnInput = false;
        });
      }
      return;
    }
    final text = replaceOnInput ? '' : digits;
    final next = switch (key) {
      '.' when text.contains('.') => text,
      '.' when text.isEmpty => '0.',
      _ when text == '0' && key != '.' => key,
      _ => '$text$key',
    };
    if (parseAmount(next.endsWith('.') ? '${next}0' : next) != null) {
      setState(() {
        digits = next;
        replaceOnInput = false;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final value = parseAmount(digits.endsWith('.') ? '${digits}0' : digits);
    return AlertDialog(
      title: const LocalizedText('Enter amount'),
      content: SizedBox(
        width: 280,
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              FittedBox(
                alignment: Alignment.centerRight,
                fit: BoxFit.scaleDown,
                child: Text(
                  digits.isEmpty ? '0' : digits,
                  style: Theme.of(context).textTheme.displaySmall,
                  semanticsLabel:
                      '${localized(context, 'Amount')} ${digits.isEmpty ? '0' : digits}',
                ),
              ),
              const SizedBox(height: 12),
              for (final row in [
                ['1', '2', '3'],
                ['4', '5', '6'],
                ['7', '8', '9'],
                ['.', '0', '⌫'],
              ])
                Row(
                  children: [
                    for (final key in row)
                      Expanded(
                        child: Padding(
                          padding: const EdgeInsets.all(3),
                          child: FilledButton.tonal(
                            style: FilledButton.styleFrom(
                              padding: EdgeInsets.zero,
                              minimumSize: const Size(0, 48),
                            ),
                            onPressed: () => _press(key),
                            child: key == '⌫'
                                ? Icon(
                                    Icons.backspace_outlined,
                                    semanticLabel: localized(context, 'Delete'),
                                  )
                                : Text(key),
                          ),
                        ),
                      ),
                  ],
                ),
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const LocalizedText('Cancel'),
        ),
        FilledButton(
          onPressed: value == null || value <= 0
              ? null
              : () => Navigator.pop(context, value),
          child: const LocalizedText('Use amount'),
        ),
      ],
    );
  }
}

/// The amount in large figures across the top of the phone's entry form.
class AmountPanel extends StatelessWidget {
  const AmountPanel({
    super.key,
    required this.controller,
    required this.inflow,
    required this.format,
    required this.tall,
    required this.onTap,
    this.error,
  });

  final TextEditingController controller;
  final bool inflow, tall;
  final String Function(int) format;
  final VoidCallback onTap;
  final String? error;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final fill = Color.lerp(
      theme.appBarTheme.backgroundColor ?? theme.colorScheme.primary,
      Colors.black,
      .45,
    )!;
    // Landscape phones have little height to spare.
    final height = MediaQuery.sizeOf(context).height;
    return Semantics(
      button: true,
      label: localized(context, 'Amount'),
      child: Material(
        color: fill,
        child: InkWell(
          onTap: onTap,
          child: Container(
            width: double.infinity,
            height: height * (tall ? .28 : .21),
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
            child: Column(
              mainAxisAlignment: MainAxisAlignment.center,
              crossAxisAlignment: CrossAxisAlignment.end,
              children: [
                Flexible(
                  child: ValueListenableBuilder(
                    valueListenable: controller,
                    builder: (context, value, _) => FittedBox(
                      fit: BoxFit.scaleDown,
                      child: Text(
                        format(parseAmount(value.text) ?? 0),
                        style: TextStyle(
                          fontSize: 72,
                          fontWeight: FontWeight.w100,
                          color: inflow
                              ? BudgetAppearance.positiveOnBand
                              : const Color(0xffff5a6c),
                        ),
                      ),
                    ),
                  ),
                ),
                if (error case final message?)
                  Text(message, style: const TextStyle(color: Colors.white)),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// The phone's number pad. Figures come in from the right, as on a till, so
/// there is no decimal point to type.
class AmountPad extends StatefulWidget {
  const AmountPad({
    super.key,
    required this.controller,
    required this.smallest,
    required this.inflow,
    required this.onDirection,
    required this.onChanged,
    required this.onDone,
  });

  final TextEditingController controller;

  /// Thousandths in the currency's smallest coin.
  final int smallest;
  final bool inflow;

  /// Null while the direction is fixed, as for a transfer.
  final ValueChanged<bool>? onDirection;
  final VoidCallback onChanged, onDone;

  @override
  State<AmountPad> createState() => _AmountPadState();
}

class _AmountPadState extends State<AmountPad> {
  /// The first figure replaces an amount that was there before.
  bool replaceOnInput = true;

  void _set(int value) {
    replaceOnInput = false;
    // Longer amounts than this are not accepted anywhere in the app.
    if (value >= 1000000000000) return;
    widget.controller.text = value == 0 ? '' : money(value);
    widget.onChanged();
  }

  void _digit(int digit) {
    final value = replaceOnInput ? 0 : parseAmount(widget.controller.text) ?? 0;
    _set(value * 10 + digit * widget.smallest);
  }

  void _delete() {
    final value = parseAmount(widget.controller.text) ?? 0;
    _set(value ~/ widget.smallest ~/ 10 * widget.smallest);
  }

  Widget _direction(bool inflow, String label, Color color) {
    final selected = widget.inflow == inflow;
    final change = widget.onDirection;
    return Expanded(
      child: Semantics(
        button: true,
        selected: selected,
        child: Material(
          color: selected ? color : Theme.of(context).colorScheme.surface,
          child: InkWell(
            onTap: change == null ? null : () => change(inflow),
            child: Center(
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8),
                child: FittedBox(
                  fit: BoxFit.scaleDown,
                  child: CapitalsText(
                    localized(context, label),
                    style: TextStyle(
                      fontSize: 24,
                      color: !selected
                          ? color
                          : Theme.of(context).brightness == Brightness.dark
                          ? BudgetAppearance.night
                          : Colors.white,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final dark = theme.brightness == Brightness.dark;
    final keyColor = dark ? BudgetAppearance.darkLine : const Color(0xffe4e4e4);
    final ink = dark
        ? BudgetAppearance.darkForeground
        : theme.appBarTheme.backgroundColor ?? theme.colorScheme.onSurface;
    Widget key(
      Widget child,
      VoidCallback onTap, {
      Color? fill,
      VoidCallback? onLongPress,
    }) => Expanded(
      child: Padding(
        padding: const EdgeInsets.all(1),
        child: Material(
          color: fill ?? keyColor,
          child: InkWell(
            onTap: onTap,
            onLongPress: onLongPress,
            child: Center(
              child: FittedBox(fit: BoxFit.scaleDown, child: child),
            ),
          ),
        ),
      ),
    );
    Widget digit(int value) => key(
      Text(
        '$value',
        style: TextStyle(fontSize: 42, fontWeight: FontWeight.w500, color: ink),
      ),
      () => _digit(value),
    );
    Widget row(List<Widget> keys) => Expanded(
      // Number pads run left to right in every language.
      child: Row(
        textDirection: TextDirection.ltr,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: keys,
      ),
    );
    return LayoutBuilder(
      builder: (context, constraints) => Column(
        children: [
          SizedBox(
            // Lower than the keys, unless a landscape phone squeezes those.
            height: math.min(60, constraints.maxHeight / 5),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _direction(
                  false,
                  'Outflow',
                  dark
                      ? theme.colorScheme.error
                      : BudgetAppearance.negativeText,
                ),
                _direction(
                  true,
                  'Inflow',
                  BudgetAppearance.positive(theme.colorScheme),
                ),
              ],
            ),
          ),
          for (final first in [1, 4, 7])
            row([for (var i = 0; i < 3; i++) digit(first + i)]),
          row([
            key(
              Icon(
                Icons.backspace,
                size: 30,
                color: ink,
                semanticLabel: localized(context, 'Delete'),
              ),
              _delete,
              onLongPress: () => _set(0),
            ),
            digit(0),
            key(
              Text(
                localized(context, 'OK'),
                style: TextStyle(
                  fontSize: 26,
                  color: BudgetAppearance.onBright(context),
                ),
              ),
              widget.onDone,
              fill: BudgetAppearance.bright(context),
            ),
          ]),
        ],
      ),
    );
  }
}
