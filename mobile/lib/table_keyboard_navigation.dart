import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

/// Keeps directional focus in a table without taking shortcuts from the
/// surrounding search fields or other text editors.
class TableKeyboardNavigation extends StatelessWidget {
  const TableKeyboardNavigation({super.key, required this.child, this.dismiss});

  final Widget child;
  final VoidCallback? dismiss;

  @override
  Widget build(BuildContext context) => FocusTraversalGroup(
    child: Shortcuts(
      shortcuts: const {
        SingleActivator(LogicalKeyboardKey.arrowUp): DirectionalFocusIntent(
          TraversalDirection.up,
        ),
        SingleActivator(LogicalKeyboardKey.arrowDown): DirectionalFocusIntent(
          TraversalDirection.down,
        ),
        SingleActivator(LogicalKeyboardKey.arrowLeft): DirectionalFocusIntent(
          TraversalDirection.left,
        ),
        SingleActivator(LogicalKeyboardKey.arrowRight): DirectionalFocusIntent(
          TraversalDirection.right,
        ),
        SingleActivator(LogicalKeyboardKey.enter): ActivateIntent(),
      },
      child: CallbackShortcuts(
        bindings: {const SingleActivator(LogicalKeyboardKey.escape): ?dismiss},
        child: child,
      ),
    ),
  );
}
