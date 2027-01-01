//! What screen readers hear.
//!
//! egui's own widgets describe themselves to AccessKit. The controls this app paints itself (the
//! budget grid, the month strip, sidebar rows, toolbar buttons) describe themselves through the
//! helpers here. [`finish_pass`] then keeps the accessibility tree in step with the screen: it
//! reflects node bounds when the window is mirrored for a right-to-left language, and swaps text
//! shaped for display (visual order, Arabic presentation forms) back to the words it says.

use eframe::egui::{self, accesskit, Context, Id, Rect, Response, Role, WidgetInfo};

/// A control that acts when clicked.
pub fn button(resp: &Response, label: &str) {
    describe(
        resp,
        WidgetInfo::labeled(Role::Button, resp.enabled(), label),
    );
}

/// One of a set of choices, such as a month in the month strip.
pub fn tab(resp: &Response, label: &str, selected: bool) {
    describe(
        resp,
        WidgetInfo::selected(Role::Tab, resp.enabled(), selected, label),
    );
}

/// An on/off control.
pub fn toggle(resp: &Response, label: &str, on: bool) {
    describe(
        resp,
        WidgetInfo::selected(Role::CheckBox, resp.enabled(), on, label),
    );
}

/// A heading that shows or hides what is under it, such as a master category row.
pub fn expander(resp: &Response, label: &str, expanded: bool) {
    button(resp, label);
    resp.ctx
        .accesskit_node_builder(resp.id, |node| node.set_expanded(expanded));
}

/// Text the app paints itself, such as an amount in the budget grid.
pub fn text(resp: &Response, label: &str) {
    describe(resp, WidgetInfo::labeled(Role::Label, true, label));
}

/// Names an egui widget that has no visible label of its own, such as a budget cell's field.
pub fn name(resp: &Response, label: &str) {
    resp.ctx
        .accesskit_node_builder(resp.id, |node| node.set_label(label));
}

/// The words behind a label, for building a longer description out of shaped pieces.
pub fn words(shown: &str) -> String {
    crate::locale::spoken(shown).unwrap_or_else(|| shown.to_owned())
}

/// [`name`], for chaining onto a symbol-only button such as "×".
pub fn named(resp: Response, label: &str) -> Response {
    name(&resp, label);
    resp
}

fn describe(resp: &Response, info: WidgetInfo) {
    resp.widget_info(|| info.clone());
}

/// Brings this pass's accessibility tree in line with what is drawn. `axis` is set when the
/// window is mirrored (x becomes `axis - x`); `fields` are the text fields that move as a block
/// instead, with how far each one moves.
pub fn finish_pass(ctx: &Context, axis: Option<f32>, fields: &[(Rect, f32)]) {
    let ids: Vec<Id> = ctx.viewport(|viewport| {
        viewport
            .this_pass
            .accesskit_state
            .as_ref()
            .map(|state| state.nodes.keys().copied().collect())
            .unwrap_or_default()
    });
    for id in ids {
        ctx.accesskit_node_builder(id, |node| {
            if let (Some(a), Some(bounds)) = (axis, node.bounds()) {
                node.set_bounds(place(bounds, a, fields));
            }
            if let Some(words) = node.label().and_then(crate::locale::spoken) {
                node.set_label(words);
            }
            if let Some(words) = node.value().and_then(crate::locale::spoken) {
                node.set_value(words);
            }
            if let Some(words) = node.description().and_then(crate::locale::spoken) {
                node.set_description(words);
            }
            if let Some(words) = node.placeholder().and_then(crate::locale::spoken) {
                node.set_placeholder(words);
            }
        });
    }
}

/// Where a node is shown: shifted with its text field, or reflected with everything else.
fn place(bounds: accesskit::Rect, a: f32, fields: &[(Rect, f32)]) -> accesskit::Rect {
    let rect = Rect::from_min_max(
        egui::pos2(bounds.x0 as f32, bounds.y0 as f32),
        egui::pos2(bounds.x1 as f32, bounds.y1 as f32),
    );
    let field = fields
        .iter()
        .find(|(field, _)| field.expand(2.0).contains_rect(rect));
    let (x0, x1) = match field {
        Some((_, shift)) => (rect.min.x + shift, rect.max.x + shift),
        None => (a - rect.max.x, a - rect.min.x),
    };
    accesskit::Rect {
        x0: f64::from(x0),
        y0: bounds.y0,
        x1: f64::from(x1),
        y1: bounds.y1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f64, x1: f64) -> accesskit::Rect {
        accesskit::Rect {
            x0,
            y0: 10.0,
            x1,
            y1: 20.0,
        }
    }

    #[test]
    fn painted_controls_reach_the_tree_and_are_mirrored() {
        let ctx = Context::default();
        ctx.enable_accesskit();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000.0, 600.0),
            )),
            ..Default::default()
        };
        let mut id = None;
        let mut output = ctx.run_ui(input, |ui| {
            let (_, resp) = ui.allocate_exact_size(egui::vec2(200.0, 30.0), egui::Sense::click());
            button(&resp, "Next month");
            id = Some(resp.id);
            finish_pass(ui.ctx(), Some(1000.0), &[]);
        });
        output.textures_delta.clear();
        let update = output
            .platform_output
            .accesskit_update
            .expect("accessibility tree");
        let (_, node) = update
            .nodes
            .iter()
            .find(|(node_id, _)| *node_id == id.expect("button id").accesskit_id())
            .expect("the painted button is in the tree");
        assert_eq!(node.role(), Role::Button);
        assert_eq!(node.label(), Some("Next month"));
        let bounds = node.bounds().expect("bounds");
        // Drawn at the left edge, so after mirroring it sits at the right edge.
        assert!((bounds.x1 - 1000.0).abs() < 20.0, "{bounds:?}");
    }

    #[test]
    fn nodes_are_reflected_like_the_screen() {
        // A 1000-point window: a node at 100..300 is drawn at 700..900.
        assert_eq!(place(rect(100.0, 300.0), 1000.0, &[]), rect(700.0, 900.0));
    }

    #[test]
    fn nodes_in_a_text_field_move_with_the_field() {
        let field = Rect::from_min_max(egui::pos2(100.0, 0.0), egui::pos2(400.0, 30.0));
        // The field 100..400 is shown at 600..900, a shift of 500.
        let fields = [(field, 500.0)];
        assert_eq!(
            place(rect(120.0, 200.0), 1000.0, &fields),
            rect(620.0, 700.0)
        );
        // A node outside the field is reflected.
        assert_eq!(
            place(rect(500.0, 550.0), 1000.0, &fields),
            rect(450.0, 500.0)
        );
    }
}
