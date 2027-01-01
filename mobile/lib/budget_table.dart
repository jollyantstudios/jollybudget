import 'package:material_ui/material_ui.dart';

import 'appearance.dart';
import 'budget.dart';
import 'localizations.dart';
import 'table_keyboard_navigation.dart';

typedef BudgetCategoryGroup =
    MapEntry<(String?, String), List<CategoryBalance>>;

class BudgetTable extends StatelessWidget {
  const BudgetTable({
    super.key,
    required this.groups,
    required this.collapsed,
    required this.toggleGroup,
    required this.categoryName,
    required this.formatAmount,
    required this.openCategory,
    required this.selectedCategory,
    required this.editAllocation,
    this.dismiss,
  });

  final List<BudgetCategoryGroup> groups;
  final Set<(String?, String)> collapsed;
  final ValueChanged<(String?, String)> toggleGroup;
  final String Function(CategoryBalance) categoryName;
  final String Function(int) formatAmount;
  final ValueChanged<CategoryBalance> openCategory;
  final String? selectedCategory;
  final ValueChanged<CategoryBalance>? editAllocation;
  final VoidCallback? dismiss;

  static const _headings = ['Category', 'Budgeted', 'Activity', 'Available'];

  Widget _columns(List<Widget> cells) => ConstrainedBox(
    constraints: const BoxConstraints(minHeight: 48),
    child: Row(
      children: [
        for (final (index, cell) in cells.indexed)
          Expanded(flex: index == 0 ? 4 : 2, child: cell),
      ],
    ),
  );

  Widget _amount(
    BuildContext context,
    String heading,
    String rowName,
    int amount, {
    bool balance = false,
    bool carries = false,
    VoidCallback? onTap,
    String? tooltip,
  }) {
    final colors = Theme.of(context).colorScheme;
    final value = formatAmount(amount);
    final label = localized(context, heading);
    final spoken = carries
        ? localizedMessage(context, '{0} carries into next month', [value])
        : value;
    final content = Padding(
      padding: const EdgeInsetsDirectional.fromSTEB(8, 12, 8, 12),
      child: Semantics(
        label: '$rowName, $label, $spoken',
        excludeSemantics: true,
        child: Align(
          alignment: AlignmentDirectional.centerEnd,
          child: FittedBox(
            fit: BoxFit.scaleDown,
            child: Text(
              carries
                  ? '$value ${Directionality.of(context) == TextDirection.rtl ? '←' : '→'}'
                  : value,
              style: TextStyle(
                fontFeatures: const [FontFeature.tabularFigures()],
                fontWeight: balance ? FontWeight.w700 : null,
                color: balance
                    ? amount < 0
                          ? colors.error
                          : amount > 0
                          ? BudgetAppearance.positive(colors)
                          : colors.onSurfaceVariant
                    : null,
              ),
            ),
          ),
        ),
      ),
    );
    if (onTap == null) return content;
    final button = InkWell(
      onTap: onTap,
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: 48),
        child: content,
      ),
    );
    return tooltip == null ? button : Tooltip(message: tooltip, child: button);
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final entries = [
      for (final group in groups) ...[
        (group: group, category: null),
        if (!collapsed.contains(group.key))
          for (final row in group.value) (group: group, category: row),
      ],
    ];
    return Padding(
      padding: const EdgeInsetsDirectional.fromSTEB(16, 0, 16, 8),
      child: Column(
        children: [
          Material(
            color: colors.surfaceContainerHighest,
            child: _columns([
              for (final (index, heading) in _headings.indexed)
                Padding(
                  padding: const EdgeInsets.all(8),
                  child: Text(
                    localized(context, heading),
                    textAlign: index == 0 ? TextAlign.start : TextAlign.end,
                    style: theme.textTheme.labelLarge,
                  ),
                ),
            ]),
          ),
          Expanded(
            child: TableKeyboardNavigation(
              dismiss: dismiss,
              child: ListView.builder(
                itemCount: entries.length,
                itemBuilder: (context, index) {
                  final (:group, :category) = entries[index];
                  if (category == null) {
                    final hidden = collapsed.contains(group.key);
                    final (id, name) = group.key;
                    final title =
                        BudgetLocalizations.maybeOf(context)
                            ?.category(id, name) ??
                        name;
                    return Material(
                      color: BudgetAppearance.group(context),
                      child: Semantics(
                        expanded: !hidden,
                        child: InkWell(
                          onTap: () => toggleGroup(group.key),
                          child: _columns([
                            Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 8,
                                vertical: 12,
                              ),
                              child: Row(
                                children: [
                                  Icon(
                                    hidden
                                        ? Icons.expand_more
                                        : Icons.expand_less,
                                    size: 18,
                                    color: colors.primary,
                                  ),
                                  const SizedBox(width: 6),
                                  Expanded(
                                    child: Text(
                                      title,
                                      style: theme.textTheme.titleSmall
                                          ?.copyWith(
                                            color: colors.primary,
                                            fontWeight: FontWeight.w700,
                                          ),
                                    ),
                                  ),
                                ],
                              ),
                            ),
                            _amount(
                              context,
                              'Budgeted',
                              title,
                              group.value.fold(
                                0,
                                (sum, row) => sum + row.budgeted,
                              ),
                            ),
                            _amount(
                              context,
                              'Activity',
                              title,
                              group.value.fold(
                                0,
                                (sum, row) => sum + row.activity,
                              ),
                            ),
                            _amount(
                              context,
                              'Available',
                              title,
                              group.value.fold(
                                0,
                                (sum, row) => sum + row.balance,
                              ),
                              balance: true,
                            ),
                          ]),
                        ),
                      ),
                    );
                  }
                  final title = categoryName(category);
                  final canEdit =
                      editAllocation != null && !category.id.contains('/__');
                  final selected = category.id == selectedCategory;
                  return Material(
                    key: ValueKey(category.id),
                    color: selected
                        ? BudgetAppearance.selection(context)
                        : Colors.transparent,
                    child: Semantics(
                      selected: selected,
                      child: Column(
                        children: [
                          _columns([
                            InkWell(
                              onTap: () => openCategory(category),
                              child: ConstrainedBox(
                                constraints: const BoxConstraints(
                                  minHeight: 48,
                                ),
                                child: Padding(
                                  padding: const EdgeInsetsDirectional.fromSTEB(
                                    32,
                                    12,
                                    8,
                                    12,
                                  ),
                                  child: Text(title),
                                ),
                              ),
                            ),
                            _amount(
                              context,
                              'Budgeted',
                              title,
                              category.budgeted,
                              onTap: canEdit
                                  ? () => editAllocation!(category)
                                  : null,
                              tooltip: canEdit
                                  ? localized(context, 'Set allocation')
                                  : null,
                            ),
                            _amount(
                              context,
                              'Activity',
                              title,
                              category.activity,
                              onTap: () => openCategory(category),
                            ),
                            _amount(
                              context,
                              'Available',
                              title,
                              category.balance,
                              balance: true,
                              carries: category.carriesOverspending,
                              onTap: () => openCategory(category),
                            ),
                          ]),
                          const Divider(height: 1),
                        ],
                      ),
                    ),
                  );
                },
              ),
            ),
          ),
        ],
      ),
    );
  }
}
