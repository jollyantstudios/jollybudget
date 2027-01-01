// Written by the desktop app's test `the_phone_app_has_the_same_schemes`.
// Change the schemes in crates/ob-desktop/src/theme.rs, not here.
part of 'scheme_colors.dart';

/// Each scheme in Light, then in Dark mode.
const _schemePalettes = <String, (SchemeColors, SchemeColors)>{
  'Blue': (
    SchemeColors(
      page: Color(0xff2c96c6),
      sidebar: Color(0xff1a6f9c),
      sidebarSelection: Color(0xff1d4d71),
      selection: Color(0xfffaf2af),
      group: Color(0xffe6f4fb),
      action: Color(0xff0a78bd),
    ),
    SchemeColors(
      page: Color(0xff183746),
      sidebar: Color(0xff174e6c),
      sidebarSelection: Color(0xff173043),
      selection: Color(0xff16425e),
      group: Color(0xff16425e),
      action: Color(0xff4196cc),
    ),
  ),
  'Forest': (
    SchemeColors(
      page: Color(0xffa7d0ba),
      sidebar: Color(0xff225b49),
      sidebarSelection: Color(0xff15382c),
      selection: Color(0xfffaf2af),
      group: Color(0xffe8f5ed),
      action: Color(0xff17674d),
    ),
    SchemeColors(
      page: Color(0xff252d2a),
      sidebar: Color(0xff2d4f45),
      sidebarSelection: Color(0xff142822),
      selection: Color(0xff25443d),
      group: Color(0xff25443d),
      action: Color(0xff659a89),
    ),
  ),
  'Plum': (
    SchemeColors(
      page: Color(0xffcab2da),
      sidebar: Color(0xff5e4170),
      sidebarSelection: Color(0xff392546),
      selection: Color(0xfffaf2af),
      group: Color(0xfff7f0fb),
      action: Color(0xff713c8f),
    ),
    SchemeColors(
      page: Color(0xff2d2a32),
      sidebar: Color(0xff53435f),
      sidebarSelection: Color(0xff2a1f33),
      selection: Color(0xff493757),
      group: Color(0xff493757),
      action: Color(0xffa483b7),
    ),
  ),
  'Orange': (
    SchemeColors(
      page: Color(0xfff4b68b),
      sidebar: Color(0xff63351d),
      sidebarSelection: Color(0xff2f190e),
      selection: Color(0xfffaf2af),
      group: Color(0xfffef0e5),
      action: Color(0xffa64500),
    ),
    SchemeColors(
      page: Color(0xff342922),
      sidebar: Color(0xff5d4336),
      sidebarSelection: Color(0xff2d1d15),
      selection: Color(0xff58361e),
      group: Color(0xff58361e),
      action: Color(0xffc28052),
    ),
  ),
  'Rose': (
    SchemeColors(
      page: Color(0xffeaa9be),
      sidebar: Color(0xff632e42),
      sidebarSelection: Color(0xff2d151e),
      selection: Color(0xfffaf2af),
      group: Color(0xfffceff4),
      action: Color(0xffa33057),
    ),
    SchemeColors(
      page: Color(0xff34282e),
      sidebar: Color(0xff5e404d),
      sidebarSelection: Color(0xff2d1a23),
      selection: Color(0xff5a3242),
      group: Color(0xff5a3242),
      action: Color(0xffc47993),
    ),
  ),
  'Gold': (
    SchemeColors(
      page: Color(0xffedc951),
      sidebar: Color(0xff604618),
      sidebarSelection: Color(0xff38280c),
      selection: Color(0xfffaf2af),
      group: Color(0xfffff2bf),
      action: Color(0xff765700),
    ),
    SchemeColors(
      page: Color(0xff312b17),
      sidebar: Color(0xff56472d),
      sidebarSelection: Color(0xff2a2112),
      selection: Color(0xff463e1f),
      group: Color(0xff463e20),
      action: Color(0xffa28d52),
    ),
  ),
  'Turquoise': (
    SchemeColors(
      page: Color(0xff8fd6d5),
      sidebar: Color(0xff0f5a5e),
      sidebarSelection: Color(0xff07383b),
      selection: Color(0xfffaf2af),
      group: Color(0xffe1f6f5),
      action: Color(0xff00686c),
    ),
    SchemeColors(
      page: Color(0xff202d2e),
      sidebar: Color(0xff225053),
      sidebarSelection: Color(0xff0c272a),
      selection: Color(0xff1d4447),
      group: Color(0xff1e4447),
      action: Color(0xff559a9d),
    ),
  ),
  'Indigo': (
    SchemeColors(
      page: Color(0xffb5bdeb),
      sidebar: Color(0xff3a4280),
      sidebarSelection: Color(0xff1f234c),
      selection: Color(0xfffaf2af),
      group: Color(0xffeff2fd),
      action: Color(0xff434ca5),
    ),
    SchemeColors(
      page: Color(0xff292b34),
      sidebar: Color(0xff41476b),
      sidebarSelection: Color(0xff1b1f38),
      selection: Color(0xff373c5e),
      group: Color(0xff373c5e),
      action: Color(0xff858bc4),
    ),
  ),
  'Graphite': (
    SchemeColors(
      page: Color(0xffc4c8cc),
      sidebar: Color(0xff444a50),
      sidebarSelection: Color(0xff26292e),
      selection: Color(0xfffaf2af),
      group: Color(0xfff0f2f3),
      action: Color(0xff4a525a),
    ),
    SchemeColors(
      page: Color(0xff2a2b2d),
      sidebar: Color(0xff45494e),
      sidebarSelection: Color(0xff1e2125),
      selection: Color(0xff3a3f44),
      group: Color(0xff3a3f44),
      action: Color(0xff8b9095),
    ),
  ),
};
