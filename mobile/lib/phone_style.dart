import 'package:material_ui/material_ui.dart';

import 'appearance.dart';
import 'localizations.dart';

/// [text] in capitals, by the rules of the app's language.
///
/// Dart's own `toUpperCase` knows no language: it would drop the dot of a
/// Turkish "i", keep the accents Greek leaves out of capitals, and turn
/// Georgian into letters few fonts have.
String capitals(BuildContext context, String text) {
  switch (Localizations.maybeLocaleOf(context)?.languageCode) {
    case 'tr' || 'az':
      return text.replaceAll('i', 'İ').toUpperCase();
    case 'el':
      const plain = {
        'Ά': 'Α', 'Έ': 'Ε', 'Ή': 'Η', 'Ί': 'Ι', //
        'Ό': 'Ο', 'Ύ': 'Υ', 'Ώ': 'Ω',
      };
      return text
          .toUpperCase()
          .split('')
          .map((letter) => plain[letter] ?? letter)
          .join();
    case 'ka':
      return text;
  }
  return text.toUpperCase();
}

/// Capitals on screen, with the original spelling for screen readers.
class CapitalsText extends StatelessWidget {
  const CapitalsText(this.text, {super.key, this.style, this.suffix = ''});

  final String text;
  final TextStyle? style;
  final String suffix;

  @override
  Widget build(BuildContext context) => Text(
    '${capitals(context, text)}$suffix',
    semanticsLabel: text,
    style: style,
  );
}

const _headingStyle = TextStyle(fontSize: 16, fontWeight: FontWeight.w700);

/// The title of a group in a list on the phone.
class SectionTitle extends StatelessWidget {
  const SectionTitle(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) => CapitalsText(
    text,
    style: _headingStyle.copyWith(color: Theme.of(context).colorScheme.primary),
  );
}

/// The bright line below a [SectionTitle].
class SectionRule extends StatelessWidget {
  const SectionRule({super.key});

  @override
  Widget build(BuildContext context) =>
      Divider(height: 2, thickness: 2, color: BudgetAppearance.bright(context));
}

/// A [SectionTitle] and its rule, as the heading of the rows that follow.
class SectionHeading extends StatelessWidget {
  const SectionHeading(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(16, 20, 16, 0),
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        Semantics(
          header: true,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(4, 0, 4, 6),
            child: SectionTitle(text),
          ),
        ),
        const SectionRule(),
      ],
    ),
  );
}

/// The wide button at the foot of the budget, register and entry form.
class WideActionButton extends StatelessWidget {
  const WideActionButton({
    super.key,
    required this.icon,
    required this.label,
    required this.onPressed,
  });

  final IconData icon;
  final String label;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) {
    final fill = BudgetAppearance.bright(context);
    return SizedBox(
      width: double.infinity,
      child: FilledButton(
        style: FilledButton.styleFrom(
          minimumSize: const Size.fromHeight(54),
          backgroundColor: fill,
          foregroundColor: BudgetAppearance.onBright(context),
          textStyle: const TextStyle(fontSize: 23, fontWeight: FontWeight.w400),
          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
        ),
        onPressed: onPressed,
        child: FittedBox(
          fit: BoxFit.scaleDown,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(icon, size: 26),
              const SizedBox(width: 8),
              LocalizedText(label),
            ],
          ),
        ),
      ),
    );
  }
}

/// The colored band with the search field at the top of a picker.
class SearchBand extends StatelessWidget {
  const SearchBand({
    super.key,
    required this.hint,
    required this.onChanged,
    this.controller,
    this.autofocus = true,
  });

  final String hint;
  final ValueChanged<String> onChanged;
  final TextEditingController? controller;
  final bool autofocus;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final dark = theme.brightness == Brightness.dark;
    final fill = dark
        ? theme.appBarTheme.backgroundColor ?? theme.colorScheme.surface
        : BudgetAppearance.bright(context);
    final ink = dark ? Colors.white : BudgetAppearance.onBright(context);
    final line = UnderlineInputBorder(borderSide: BorderSide(color: ink));
    return ColoredBox(
      color: fill,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(20, 14, 20, 16),
        child: TextField(
          controller: controller,
          autofocus: autofocus,
          cursorColor: ink,
          style: TextStyle(color: ink, fontSize: 19),
          decoration: InputDecoration(
            isDense: true,
            hintText: hint,
            hintStyle: TextStyle(color: ink),
            enabledBorder: line,
            focusedBorder: UnderlineInputBorder(
              borderSide: BorderSide(color: ink, width: 2),
            ),
            contentPadding: const EdgeInsets.symmetric(
              horizontal: 6,
              vertical: 10,
            ),
          ),
          onChanged: onChanged,
        ),
      ),
    );
  }
}

/// A field of the phone's entry form: its name on one side, its value on the
/// other, and a line below.
class FieldRow extends StatelessWidget {
  const FieldRow({
    super.key,
    required this.label,
    this.value = '',
    this.placeholder = false,
    this.onTap,
    this.child,
  });

  final String label, value;

  /// Whether [value] asks for a choice rather than showing one.
  final bool placeholder;
  final VoidCallback? onTap;

  /// Shown in place of [value].
  final Widget? child;

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final row = Semantics(
      button: onTap != null,
      child: InkWell(
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12),
          child: DecoratedBox(
            decoration: BoxDecoration(
              border: Border(bottom: Divider.createBorderSide(context)),
            ),
            child: ConstrainedBox(
              constraints: const BoxConstraints(minHeight: 60),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 8),
                child: Row(
                  children: [
                    ConstrainedBox(
                      constraints: BoxConstraints(
                        maxWidth: MediaQuery.sizeOf(context).width * .45,
                      ),
                      child: Text(
                        '$label:',
                        style: TextStyle(
                          fontSize: 18,
                          fontWeight: FontWeight.w700,
                          color: colors.onSurface,
                        ),
                      ),
                    ),
                    const SizedBox(width: 12),
                    Expanded(
                      child:
                          child ??
                          Text(
                            value,
                            textAlign: TextAlign.end,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              fontSize: 18,
                              fontStyle: placeholder ? FontStyle.italic : null,
                              color: placeholder
                                  ? colors.onSurfaceVariant
                                  : colors.onSurface,
                            ),
                          ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
    // Controls inside the row keep names of their own.
    return child == null ? MergeSemantics(child: row) : row;
  }
}

/// The colors of transaction flags, dark enough to see on a pale row.
const flagColors = <String, Color>{
  'Red': Color(0xffd43d2e),
  'Orange': Color(0xffd9730d),
  'Yellow': Color(0xffb88a00),
  'Green': Color(0xff4b8f24),
  'Blue': Color(0xff2f7bc4),
  'Purple': Color(0xff8a55b5),
};
