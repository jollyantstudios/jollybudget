import 'package:material_ui/material_ui.dart';

part 'scheme_palettes.dart';

/// A desktop color scheme, as desktop shows it in Light or Dark mode.
///
/// The built-in schemes are in `scheme_palettes.dart`, which the desktop app
/// writes. A custom accent is fitted here by the same rules as
/// `crates/ob-desktop/src/theme.rs`.
@immutable
class SchemeColors extends ThemeExtension<SchemeColors> {
  const SchemeColors({
    required this.page,
    required this.sidebar,
    required this.sidebarSelection,
    required this.selection,
    required this.group,
    required this.action,
  });

  /// A built-in scheme, or Blue if there is none by that name.
  factory SchemeColors.named(String name, Brightness brightness) {
    final (light, dark) = _schemePalettes[name] ?? _schemePalettes['Blue']!;
    return brightness == Brightness.dark ? dark : light;
  }

  factory SchemeColors.custom(Color accent, Brightness brightness) {
    Color mix(int base, double amount) =>
        Color.lerp(Color.fromARGB(255, base, base, base), accent, amount)!;
    final page = mix(255, .25);
    final sidebar = _readable(mix(25, .30), 6);
    final sidebarSelection = mix(0, .24);
    final action = _readable(accent, 5.5);
    return brightness == Brightness.dark
        ? _fitDark(page, sidebar, sidebarSelection, action)
        : _fitLight(page, sidebar, sidebarSelection, mix(255, .20), action);
  }

  /// The workspace behind everything on desktop.
  final Color page;

  /// The sidebar, and its selected row.
  final Color sidebar;
  final Color sidebarSelection;

  /// Selected rows in the budget and register.
  final Color selection;

  /// Master category rows.
  final Color group;

  /// Links, buttons and other marks in the scheme's color.
  final Color action;

  static SchemeColors _fitLight(
    Color page,
    Color ownSidebar,
    Color ownSelection,
    Color tint,
    Color ownAction,
  ) {
    final blue = SchemeColors.named('Blue', Brightness.light);
    final band = contrast(blue.sidebarSelection, blue.sidebar);
    // Not so dark that the selected row has no room to be darker still.
    final sidebar = _shade(
      _shade(
        ownSidebar,
        Colors.white,
        (c) => contrast(Colors.black, c) >= band * 1.1,
      ),
      Colors.black,
      (c) => contrast(Colors.white, c) >= contrast(Colors.white, blue.sidebar),
    );
    return SchemeColors(
      page: page,
      sidebar: sidebar,
      sidebarSelection: _shade(
        ownSelection,
        Colors.black,
        (c) =>
            contrast(c, sidebar) >= band &&
            contrast(Colors.white, c) >=
                contrast(Colors.white, blue.sidebarSelection),
      ),
      // Every scheme keeps the yellow of YNAB 4's ticked rows.
      selection: blue.selection,
      group: _asLightAs(tint, blue.group, _lightText),
      action: _shade(
        ownAction,
        Colors.black,
        (c) => contrast(c, Colors.white) >= contrast(blue.action, Colors.white),
      ),
    );
  }

  static SchemeColors _fitDark(
    Color lightPage,
    Color lightSidebar,
    Color lightSelection,
    Color accent,
  ) {
    final blue = SchemeColors.named('Blue', Brightness.dark);
    const night = Color(0xff101214);
    final sidebar = _asLightAs(
      Color.lerp(lightSidebar, night, .35)!,
      blue.sidebar,
      _darkSideText,
    );
    final row = Color.lerp(accent, _darkSurface, .62)!;
    return SchemeColors(
      page: _shade(
        Color.lerp(lightPage, night, .72)!,
        Colors.black,
        (c) =>
            contrast(_darkText, c) >= contrast(_darkText, blue.page) &&
            contrast(sidebar, c) >= contrast(blue.sidebar, blue.page),
      ),
      sidebar: sidebar,
      sidebarSelection: _shade(
        Color.lerp(lightSelection, night, .5)!,
        Colors.black,
        (c) =>
            contrast(c, sidebar) >=
                contrast(blue.sidebarSelection, blue.sidebar) &&
            contrast(_darkSideText, c) >=
                contrast(_darkSideText, blue.sidebarSelection),
      ),
      selection: _asLightAs(row, blue.selection, _darkText),
      group: _asLightAs(row, blue.group, _darkText),
      action: _shade(
        accent,
        Colors.white,
        (c) => contrast(c, _darkSurface) >= contrast(blue.action, _darkSurface),
      ),
    );
  }

  static const _lightText = Color(0xff2f312f);
  static const _darkText = Color(0xffe2e5e8);
  static const _darkSideText = Color(0xffeceef0);
  static const _darkSurface = Color(0xff1e2124);

  static double contrast(Color a, Color b) {
    final x = a.computeLuminance();
    final y = b.computeLuminance();
    return x > y ? (x + .05) / (y + .05) : (y + .05) / (x + .05);
  }

  /// [color], darkened until white text on it, or it on white, is readable.
  static Color _readable(Color color, double minimum) {
    var tone = color;
    while (contrast(tone, Colors.white) < minimum) {
      tone = Color.lerp(tone, Colors.black, .12)!;
    }
    return tone;
  }

  /// The nearest shade of [color] that passes [enough], moving towards [end].
  static Color _shade(Color color, Color end, bool Function(Color) enough) {
    for (var step = 0; step <= 200; step++) {
      final shade = Color.lerp(color, end, step / 200)!;
      if (enough(shade)) return shade;
    }
    return end;
  }

  /// [color] made as light or dark as [model], keeping its hue, and never
  /// worse than [model] behind [text].
  static Color _asLightAs(Color color, Color model, Color text) {
    final target = contrast(text, model);
    final darker = text.computeLuminance() > model.computeLuminance();
    final away = darker ? Colors.black : Colors.white;
    final near = darker ? Colors.white : Colors.black;
    final start = _shade(color, away, (c) => contrast(text, c) >= target);
    var best = start;
    for (var step = 1; step <= 400; step++) {
      final shade = Color.lerp(start, near, step / 400)!;
      if (contrast(text, shade) < target) break;
      best = shade;
    }
    return best;
  }

  @override
  SchemeColors copyWith({
    Color? page,
    Color? sidebar,
    Color? sidebarSelection,
    Color? selection,
    Color? group,
    Color? action,
  }) => SchemeColors(
    page: page ?? this.page,
    sidebar: sidebar ?? this.sidebar,
    sidebarSelection: sidebarSelection ?? this.sidebarSelection,
    selection: selection ?? this.selection,
    group: group ?? this.group,
    action: action ?? this.action,
  );

  @override
  SchemeColors lerp(SchemeColors? other, double t) {
    if (other == null) return this;
    return SchemeColors(
      page: Color.lerp(page, other.page, t)!,
      sidebar: Color.lerp(sidebar, other.sidebar, t)!,
      sidebarSelection: Color.lerp(
        sidebarSelection,
        other.sidebarSelection,
        t,
      )!,
      selection: Color.lerp(selection, other.selection, t)!,
      group: Color.lerp(group, other.group, t)!,
      action: Color.lerp(action, other.action, t)!,
    );
  }
}
