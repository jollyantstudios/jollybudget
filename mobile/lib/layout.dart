/// Layout breakpoints and pane sizes shared by the phone and tablet layouts.
///
/// Window widths follow the Material 3 window size classes and are compared
/// with `MediaQuery.sizeOf(context).width`. Pane widths are the room a layout
/// needs inside its parent and are compared with `LayoutBuilder` constraints.
/// The combined widths are spelled out as sums so a pane size change moves
/// every breakpoint that depends on it.
abstract final class AppLayout {
  // Window size classes.

  /// From here on: navigation rail, tablet dialogs and table layouts. Below
  /// it the window is compact: bottom navigation and full-screen dialogs.
  static const mediumWindow = 600.0;

  /// Room for the navigation sidebar instead of the rail.
  static const expandedWindow = 840.0;

  /// Room for the wider sidebar.
  static const largeWindow = 1200.0;

  // Fixed sizes.

  static const divider = 1.0;
  static const sidebar = 240.0;
  static const wideSidebar = 264.0;

  /// The detail pane beside the budget table and register, and the docked
  /// transaction editor.
  static const detailPane = 320.0;

  /// The detail pane beside scheduled transactions.
  static const scheduleDetailPane = 300.0;

  /// Widest a form, settings page or picker grows before it is centred.
  static const readableWidth = 640.0;

  /// Widest a standard dialog grows.
  static const dialogWidth = 560.0;

  // Pane widths.

  /// Narrowest budget table or register that keeps its amount columns.
  static const table = 580.0;

  /// Register wide enough to give category (and account) their own columns.
  static const tableWithCategory = 760.0;

  /// Table plus the detail pane.
  static const tableWithDetail = table + divider + detailPane;

  /// Scheduled transactions and ZIP transaction lists switch from list tiles
  /// to table rows.
  static const listTable = 680.0;

  /// Scheduled transactions table plus its detail pane.
  static const listWithDetail = listTable + divider + scheduleDetailPane;

  /// Window wide enough to dock the transaction editor at the side, keeping
  /// the sidebar and the register table visible.
  static const dockedEditorWindow = wideSidebar + divider + tableWithDetail;
}
