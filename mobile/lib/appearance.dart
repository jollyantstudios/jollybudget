import 'package:material_ui/material_ui.dart';

import 'scheme_colors.dart';

/// Presets, persisted values and colors match Jolly Budget desktop.
class BudgetAppearance {
  const BudgetAppearance._(this.value, {this.accent, this.lightDrawer = false});

  static const blue = BudgetAppearance._('Blue');
  static const forest = BudgetAppearance._('Forest');
  static const plum = BudgetAppearance._('Plum');
  static const orange = BudgetAppearance._('Orange');
  static const rose = BudgetAppearance._('Rose');
  static const gold = BudgetAppearance._('Gold');
  static const turquoise = BudgetAppearance._('Turquoise');
  static const indigo = BudgetAppearance._('Indigo');
  static const graphite = BudgetAppearance._('Graphite');

  /// Blue with a pale navigation drawer. Only the phone app has it.
  static const lightSidebar = BudgetAppearance._(
    'Light Sidebar',
    lightDrawer: true,
  );
  static const presets = [
    blue,
    forest,
    plum,
    orange,
    rose,
    gold,
    turquoise,
    indigo,
    graphite,
  ];

  final String value;

  /// The color the user chose, for a custom accent.
  final Color? accent;
  final bool lightDrawer;

  /// The color to start from when the user makes a custom accent.
  Color get seed => accent ?? colors(Brightness.light).action;

  /// Fitted custom accents, which take longer to work out than to look up.
  static final _custom = <(Color, Brightness), SchemeColors>{};

  /// The phone's own version of Blue: the teal of the phone app that people
  /// are moving from, where desktop has the azure of its desktop app. Text is a
  /// shade darker than it was there, to stay readable.
  static const _teal = SchemeColors(
    page: Color(0xff42c8e6),
    sidebar: Color(0xff067689),
    sidebarSelection: Color(0xff004f66),
    selection: Color(0xfffaf2af),
    group: Color(0xffe3f5fa),
    action: Color(0xff09758d),
  );
  static const _darkTeal = SchemeColors(
    page: Color(0xff15323b),
    sidebar: Color(0xff114b5c),
    sidebarSelection: Color(0xff082b36),
    selection: Color(0xff113f4b),
    group: Color(0xff113f4b),
    action: Color(0xff3ba9c1),
  );
  static const _tealBar = Color(0xff12414f);

  bool get _isTeal => accent == null && (value == 'Blue' || lightDrawer);

  /// The bar at the top of every page.
  Color barFor(Brightness brightness) =>
      _isTeal ? _tealBar : colors(brightness).sidebar;

  /// Icons in the bar: the scheme's bright color where that is easy to see.
  Color _barIcon(Brightness brightness) {
    final scheme = colors(brightness);
    final tone = brightness == Brightness.light
        ? scheme.page
        : Color.lerp(scheme.action, Colors.white, .3)!;
    return contrast(tone, barFor(brightness)) >= 4.5 ? tone : Colors.white;
  }

  /// Desktop's colors for this scheme, except for Blue.
  SchemeColors colors(Brightness brightness) {
    if (_isTeal) return brightness == Brightness.dark ? _darkTeal : _teal;
    final colors = accent == null
        ? SchemeColors.named(value, brightness)
        : _custom.putIfAbsent((
            accent!,
            brightness,
          ), () => SchemeColors.custom(accent!, brightness));
    if (brightness == Brightness.light) return colors;
    // The phone prints more secondary text on these rows than desktop does.
    return colors.copyWith(
      selection: _darkenFor(colors.selection, darkSubdued),
      group: _darkenFor(colors.group, darkSubdued),
    );
  }

  static BudgetAppearance? parseCustom(String value) {
    final input = value.trim();
    if (!RegExp(r'^#[0-9a-fA-F]{6}$').hasMatch(input)) return null;
    return BudgetAppearance._(
      input.toUpperCase(),
      accent: Color(0xff000000 | int.parse(input.substring(1), radix: 16)),
    );
  }

  static BudgetAppearance fromSaved(String value) {
    final input = value.trim();
    if (input == lightSidebar.value) return lightSidebar;
    return presets.firstWhere(
      (preset) => preset.value == input,
      orElse: () => parseCustom(input) ?? blue,
    );
  }

  static double contrast(Color a, Color b) => SchemeColors.contrast(a, b);

  /// Darkens [color] until it and [other] are readable together.
  static Color _darkenFor(Color color, Color other, {double minimum = 4.5}) {
    var tone = color;
    while (contrast(tone, other) < minimum) {
      tone = Color.lerp(tone, Colors.black, .06)!;
    }
    return tone;
  }

  static const neutral = Color(0xfffcfdfe);
  static const foreground = Color(0xff202b31);
  static const subdued = Color(0xff4d5d65);
  static const negativeBadge = Color(0xfffcfdfe);
  static const negativeText = Color(0xffcc2545);
  static const positiveText = Color(0xff0a7a49);

  /// Desktop Dark mode's surfaces and text, so both apps look alike at night.
  static const night = Color(0xff101214);
  static const darkSurface = Color(0xff1e2124);
  static const darkForeground = Color(0xffe2e5e8);
  static const darkSubdued = Color(0xffa0a6ac);
  static const darkLine = Color(0xff383d42);
  static const darkPositiveText = Color(0xff82c43c);

  /// A selected row in the budget or register.
  static Color selection(BuildContext context) {
    final theme = Theme.of(context);
    return theme.extension<SchemeColors>()?.selection ??
        theme.colorScheme.secondaryContainer;
  }

  /// A master category row.
  static Color group(BuildContext context) {
    final theme = Theme.of(context);
    return theme.extension<SchemeColors>()?.group ??
        theme.colorScheme.surfaceContainerLow;
  }

  /// Green for money available, readable on this scheme's surface.
  static Color positive(ColorScheme colors) =>
      colors.brightness == Brightness.dark ? darkPositiveText : positiveText;

  /// Nothing available: quieter than money that is there.
  static Color zero(ColorScheme colors) => colors.brightness == Brightness.dark
      ? darkSubdued
      : const Color(0xff6c6c6c);

  /// The color for an amount in a list.
  static Color amount(ColorScheme colors, int amount) => amount < 0
      ? colors.error
      : amount > 0
      ? positive(colors)
      : zero(colors);

  /// The scheme's bright color, for wide buttons and the lines below headings.
  static Color bright(BuildContext context) {
    final theme = Theme.of(context);
    return theme.brightness == Brightness.dark
        ? theme.colorScheme.primary
        : theme.extension<SchemeColors>()?.page ?? theme.colorScheme.primary;
  }

  /// Text on [bright].
  static Color onBright(BuildContext context) {
    final fill = bright(context);
    return [
      foreground,
      Colors.white,
      Theme.of(context).colorScheme.onPrimary,
    ].reduce((a, b) => contrast(b, fill) > contrast(a, fill) ? b : a);
  }

  /// The bands above the register: the cleared balances, then the working
  /// balance when there is money and when there is none.
  static ({Color cleared, Color positive, Color negative}) balanceBands(
    BuildContext context,
  ) {
    final theme = Theme.of(context);
    final dark = theme.brightness == Brightness.dark;
    final scheme = theme.extension<SchemeColors>();
    return (
      cleared: dark || scheme == null || scheme == _teal
          ? const Color(0xff202040)
          : scheme.sidebarSelection,
      positive: dark ? const Color(0xff0a6b41) : const Color(0xff0b8550),
      negative: dark ? const Color(0xffa3223a) : const Color(0xffcc2545),
    );
  }

  /// Red and green on the dark bands of the register and entry form.
  static const negativeOnBand = Color(0xffff8a9a);
  static const positiveOnBand = Color(0xff5fdc9b);

  Color get drawerSurface => drawerSurfaceFor(Brightness.light);

  /// The navigation drawer's color: desktop's sidebar, or a tint of the
  /// surface for the light drawer.
  Color drawerSurfaceFor(Brightness brightness) {
    final colors = this.colors(brightness);
    if (!lightDrawer) return colors.sidebar;
    return brightness == Brightness.dark
        ? Color.lerp(darkSurface, colors.action, .06)!
        : Color.lerp(colors.action, neutral, .94)!;
  }

  /// The drawer deepens a little towards its foot.
  Gradient? drawerGradient(Brightness brightness) {
    if (lightDrawer) return null;
    final surface = drawerSurfaceFor(brightness);
    return LinearGradient(
      begin: Alignment.topCenter,
      end: Alignment.bottomCenter,
      colors: [surface, Color.lerp(surface, Colors.black, .1)!],
    );
  }

  /// Whether the drawer is pale, so the status bar over it needs dark icons.
  bool paleDrawer(Brightness brightness) =>
      lightDrawer && brightness == Brightness.light;

  ThemeData drawerTheme(ThemeData base) {
    if (lightDrawer) return base;
    const foreground = Colors.white;
    const selected = Colors.white;
    const muted = Colors.white;
    final surface = drawerSurfaceFor(base.brightness);
    final selectedSurface = colors(base.brightness).sidebarSelection;
    return base.copyWith(
      drawerTheme: DrawerThemeData(backgroundColor: surface),
      colorScheme: base.colorScheme.copyWith(
        onSurface: foreground,
        onSurfaceVariant: muted,
        primary: selected,
        outlineVariant: muted.withValues(alpha: .36),
      ),
      textTheme: base.textTheme.apply(
        bodyColor: foreground,
        displayColor: foreground,
      ),
      iconTheme: const IconThemeData(color: muted),
      dividerTheme: DividerThemeData(color: muted.withValues(alpha: .36)),
      listTileTheme: ListTileThemeData(
        textColor: foreground,
        iconColor: muted,
        selectedColor: selected,
        selectedTileColor: selectedSurface,
      ),
      expansionTileTheme: const ExpansionTileThemeData(
        textColor: foreground,
        collapsedTextColor: foreground,
        iconColor: muted,
        collapsedIconColor: muted,
      ),
    );
  }

  AppBarTheme _barTheme(Brightness brightness) {
    final icons = IconThemeData(color: _barIcon(brightness), size: 24);
    return AppBarTheme(
      backgroundColor: barFor(brightness),
      foregroundColor: Colors.white,
      surfaceTintColor: Colors.transparent,
      iconTheme: icons,
      actionsIconTheme: icons,
      toolbarHeight: 50,
    );
  }

  ThemeData buildTheme({Brightness brightness = Brightness.light}) {
    if (brightness == Brightness.dark) return _buildDarkTheme();
    const surface = neutral;
    final scheme = this.colors(Brightness.light);
    final colors = ColorScheme.fromSeed(seedColor: scheme.action).copyWith(
      surface: surface,
      onSurface: foreground,
      onSurfaceVariant: subdued,
      primary: scheme.action,
      onPrimary: Colors.white,
      primaryContainer: Color.lerp(scheme.page, Colors.white, .5),
      onPrimaryContainer: foreground,
      error: negativeText,
    );
    final theme = ThemeData(
      colorScheme: colors,
      extensions: [scheme],
      scaffoldBackgroundColor: surface,
      visualDensity: VisualDensity.standard,
      materialTapTargetSize: MaterialTapTargetSize.padded,
      useMaterial3: true,
      textTheme: const TextTheme(titleLarge: TextStyle(fontSize: 20)),
      appBarTheme: _barTheme(Brightness.light),
      drawerTheme: DrawerThemeData(backgroundColor: drawerSurface),
      listTileTheme: ListTileThemeData(
        selectedColor: _darkenFor(scheme.action, scheme.group),
        selectedTileColor: scheme.group,
        iconColor: subdued,
      ),
      dividerTheme: const DividerThemeData(color: Color(0xffdfe2e4)),
      floatingActionButtonTheme: FloatingActionButtonThemeData(
        backgroundColor: scheme.action,
        foregroundColor: Colors.white,
      ),
    );
    return theme;
  }

  /// Desktop Dark mode's version of the scheme, on desktop Dark's surfaces.
  ThemeData _buildDarkTheme() {
    const surface = darkSurface;
    final scheme = this.colors(Brightness.dark);
    final action = scheme.action;
    final onAction = contrast(night, action) >= contrast(Colors.white, action)
        ? night
        : Colors.white;
    final colors =
        ColorScheme.fromSeed(
          seedColor: action,
          brightness: Brightness.dark,
        ).copyWith(
          surface: surface,
          onSurface: darkForeground,
          onSurfaceVariant: darkSubdued,
          primary: action,
          onPrimary: onAction,
        );
    return ThemeData(
      colorScheme: colors,
      extensions: [scheme],
      scaffoldBackgroundColor: surface,
      visualDensity: VisualDensity.standard,
      materialTapTargetSize: MaterialTapTargetSize.padded,
      useMaterial3: true,
      textTheme: const TextTheme(titleLarge: TextStyle(fontSize: 20)),
      appBarTheme: _barTheme(Brightness.dark),
      drawerTheme: DrawerThemeData(
        backgroundColor: drawerSurfaceFor(Brightness.dark),
      ),
      // Light text on an accent-tinted row: the accent itself is only just
      // readable on the dark surface, so any tint behind it would drop it
      // below 4.5:1.
      listTileTheme: ListTileThemeData(
        selectedColor: darkForeground,
        selectedTileColor: scheme.group,
        iconColor: darkSubdued,
      ),
      dividerTheme: const DividerThemeData(color: darkLine),
      floatingActionButtonTheme: FloatingActionButtonThemeData(
        backgroundColor: action,
        foregroundColor: onAction,
      ),
    );
  }
}
