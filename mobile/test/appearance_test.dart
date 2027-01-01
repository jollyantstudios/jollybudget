import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:jolly_budget_mobile/appearance.dart';
import 'package:jolly_budget_mobile/scheme_colors.dart';

void main() {
  test('desktop theme values round-trip through mobile appearance', () {
    for (final preset in BudgetAppearance.presets) {
      expect(BudgetAppearance.fromSaved(preset.value), same(preset));
    }
    expect(BudgetAppearance.fromSaved(' #0a34ce ').value, '#0A34CE');
    expect(BudgetAppearance.fromSaved('Light Sidebar').lightDrawer, isTrue);
    for (final invalid in ['#FFF', '#12w567', '#FFFFFF00', 'Garbage']) {
      expect(BudgetAppearance.parseCustom(invalid), isNull);
      expect(BudgetAppearance.fromSaved(invalid), same(BudgetAppearance.blue));
    }
  });

  test('Blue is teal on the phone', () {
    for (final appearance in [
      BudgetAppearance.blue,
      BudgetAppearance.lightSidebar,
    ]) {
      final theme = appearance.buildTheme();
      expect(theme.appBarTheme.backgroundColor, const Color(0xff12414f));
      expect(theme.colorScheme.primary, const Color(0xff09758d));
      expect(theme.extension<SchemeColors>()!.page, const Color(0xff42c8e6));
    }
  });

  test('the other built-in schemes use the colors of the desktop app', () {
    expect(
      BudgetAppearance.forest.colors(Brightness.light).page,
      const Color(0xffa7d0ba),
    );
    // Every preset has colors of its own rather than falling back to Blue.
    for (final brightness in Brightness.values) {
      expect({
        for (final preset in BudgetAppearance.presets)
          preset.colors(brightness).action,
      }, hasLength(BudgetAppearance.presets.length));
    }
  });

  test('the drawer keeps text readable in every scheme', () {
    for (final appearance in BudgetAppearance.presets) {
      final drawer = appearance.drawerTheme(appearance.buildTheme());
      final surface = drawer.drawerTheme.backgroundColor!;
      for (final text in [
        drawer.colorScheme.onSurface,
        drawer.colorScheme.onSurfaceVariant,
      ]) {
        expect(
          BudgetAppearance.contrast(text, surface),
          greaterThanOrEqualTo(4.5),
          reason: appearance.value,
        );
      }
      expect(
        drawer.listTileTheme.selectedTileColor!.computeLuminance(),
        lessThan(surface.computeLuminance()),
        reason: appearance.value,
      );
    }
  });

  testWidgets('the wide button is readable in every scheme', (tester) async {
    for (final brightness in Brightness.values) {
      for (final appearance in [
        ...BudgetAppearance.presets,
        BudgetAppearance.lightSidebar,
        BudgetAppearance.fromSaved('#000000'),
        BudgetAppearance.fromSaved('#FFFF00'),
      ]) {
        late Color fill, text;
        await tester.pumpWidget(
          Theme(
            data: appearance.buildTheme(brightness: brightness),
            child: Builder(
              builder: (context) {
                fill = BudgetAppearance.bright(context);
                text = BudgetAppearance.onBright(context);
                return const SizedBox();
              },
            ),
          ),
        );
        expect(
          BudgetAppearance.contrast(text, fill),
          greaterThanOrEqualTo(4.5),
          reason: '$brightness ${appearance.value}',
        );
      }
    }
  });

  test('icons in the bar and amounts in lists are readable', () {
    for (final brightness in Brightness.values) {
      for (final appearance in BudgetAppearance.presets) {
        final theme = appearance.buildTheme(brightness: brightness);
        final bar = theme.appBarTheme;
        expect(
          BudgetAppearance.contrast(
            bar.actionsIconTheme!.color!,
            bar.backgroundColor!,
          ),
          greaterThanOrEqualTo(4.5),
          reason: '$brightness ${appearance.value}',
        );
        for (final amount in [-1, 0, 1]) {
          expect(
            BudgetAppearance.contrast(
              BudgetAppearance.amount(theme.colorScheme, amount),
              theme.colorScheme.surface,
            ),
            greaterThanOrEqualTo(4.5),
            reason: '$brightness ${appearance.value} $amount',
          );
        }
      }
    }
  });

  test('rows keep text readable in every scheme', () {
    for (final brightness in Brightness.values) {
      for (final appearance in [
        ...BudgetAppearance.presets,
        BudgetAppearance.lightSidebar,
        for (final hex in ['#FFFFFF', '#000000', '#FFFF00', '#04FFBD'])
          BudgetAppearance.fromSaved(hex),
      ]) {
        final theme = appearance.buildTheme(brightness: brightness);
        final colors = theme.colorScheme;
        final scheme = theme.extension<SchemeColors>()!;
        for (final row in [scheme.selection, scheme.group]) {
          for (final text in [
            colors.onSurface,
            colors.onSurfaceVariant,
            BudgetAppearance.positive(colors),
          ]) {
            expect(
              BudgetAppearance.contrast(text, row),
              greaterThanOrEqualTo(4.5),
              reason: '$brightness ${appearance.value}',
            );
          }
        }
      }
    }
  });

  test('the negative balance badge has readable foreground contrast', () {
    expect(
      BudgetAppearance.contrast(
        BudgetAppearance.negativeBadge,
        BudgetAppearance.negativeText,
      ),
      greaterThanOrEqualTo(4.5),
    );
  });

  test('presets and extreme custom colors keep important text legible', () {
    for (final appearance in [
      ...BudgetAppearance.presets,
      BudgetAppearance.lightSidebar,
      for (final hex in ['#FFFFFF', '#000000', '#FFFF00', '#04FFBD'])
        BudgetAppearance.fromSaved(hex),
    ]) {
      final theme = appearance.buildTheme();
      final colors = theme.colorScheme;
      final drawer = appearance.drawerTheme(theme);
      final pairs = [
        (
          theme.appBarTheme.foregroundColor!,
          theme.appBarTheme.backgroundColor!,
        ),
        (colors.onPrimary, colors.primary),
        (colors.primary, colors.surface),
        (colors.onSurface, colors.surface),
        (
          drawer.colorScheme.onSurfaceVariant,
          drawer.drawerTheme.backgroundColor!,
        ),
        (
          drawer.listTileTheme.selectedColor!,
          drawer.listTileTheme.selectedTileColor!,
        ),
      ];
      for (final (foreground, background) in pairs) {
        expect(
          BudgetAppearance.contrast(foreground, background),
          greaterThanOrEqualTo(4.5),
          reason: appearance.value,
        );
      }
      expect(theme.materialTapTargetSize, MaterialTapTargetSize.padded);
    }
  });

  test('dark themes keep important text legible for every accent', () {
    for (final appearance in [
      ...BudgetAppearance.presets,
      BudgetAppearance.lightSidebar,
      for (final hex in ['#FFFFFF', '#000000', '#FFFF00', '#04FFBD'])
        BudgetAppearance.fromSaved(hex),
    ]) {
      final theme = appearance.buildTheme(brightness: Brightness.dark);
      final colors = theme.colorScheme;
      final drawer = appearance.drawerTheme(theme);
      expect(theme.brightness, Brightness.dark, reason: appearance.value);
      final pairs = [
        (
          theme.appBarTheme.foregroundColor!,
          theme.appBarTheme.backgroundColor!,
        ),
        (colors.onPrimary, colors.primary),
        (colors.primary, colors.surface),
        (colors.onSurface, colors.surface),
        (colors.onSurfaceVariant, colors.surface),
        (BudgetAppearance.positive(colors), colors.surface),
        (
          drawer.colorScheme.onSurfaceVariant,
          drawer.drawerTheme.backgroundColor!,
        ),
        (
          drawer.listTileTheme.selectedColor!,
          drawer.listTileTheme.selectedTileColor!,
        ),
      ];
      for (final (foreground, background) in pairs) {
        expect(
          BudgetAppearance.contrast(foreground, background),
          greaterThanOrEqualTo(4.5),
          reason: appearance.value,
        );
      }
      expect(appearance.paleDrawer(Brightness.dark), isFalse);
    }
    expect(BudgetAppearance.lightSidebar.paleDrawer(Brightness.light), isTrue);
  });

  test('no scheme has less contrast than the desktop default', () {
    List<(String, Color, Color)> pairs(
      BudgetAppearance appearance,
      Brightness brightness,
    ) {
      final theme = appearance.buildTheme(brightness: brightness);
      final colors = theme.colorScheme;
      final bar = theme.appBarTheme;
      final tile = theme.listTileTheme;
      final drawer = appearance.drawerTheme(theme);
      final drawerSurface = appearance.drawerSurfaceFor(brightness);
      final row = drawer.listTileTheme;
      return [
        ('title bar', bar.foregroundColor!, bar.backgroundColor!),
        ('link', colors.primary, colors.surface),
        ('button', colors.onPrimary, colors.primary),
        ('text', colors.onSurface, colors.surface),
        ('weak text', colors.onSurfaceVariant, colors.surface),
        ('positive', BudgetAppearance.positive(colors), colors.surface),
        ('selected tile', tile.selectedColor!, tile.selectedTileColor!),
        ('tile icon', tile.iconColor!, tile.selectedTileColor!),
        ('drawer', row.textColor!, drawerSurface),
        ('drawer icon', row.iconColor!, drawerSurface),
        ('selected row', row.selectedColor!, row.selectedTileColor!),
        ('row band', row.selectedTileColor!, drawerSurface),
      ];
    }

    for (final brightness in Brightness.values) {
      // The contrast of each pair in desktop's Blue, which the schemes were
      // fitted to. Red and green are close to the old phone app's, so they
      // are held to the usual 4.5 instead.
      final standard = brightness == Brightness.light
          ? const [
              5.5, 4.6, 4.7, 4.5, 4.5, 4.5, 4.6, 4.5, 5.3, 5.1, 8.9, 1.6, //
            ]
          : const [
              8.9, 4.9, 5.7, 4.5, 4.5, 4.5, 8.8, 4.5, 8.5, 8.3, 13.4, 1.5, //
            ];
      for (final appearance in [
        ...BudgetAppearance.presets,
        for (final hex in ['#FFFFFF', '#000000', '#FFFF00', '#0000FF'])
          BudgetAppearance.fromSaved(hex),
      ]) {
        for (final (index, (name, foreground, background)) in pairs(
          appearance,
          brightness,
        ).indexed) {
          expect(
            BudgetAppearance.contrast(foreground, background),
            greaterThanOrEqualTo(standard[index]),
            reason: '$brightness ${appearance.value}: $name',
          );
        }
      }
    }
  });
}
