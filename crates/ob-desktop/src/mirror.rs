//! Right-to-left layout for Arabic, Urdu, Persian and Hebrew.
//!
//! The screens are laid out once, left to right, and the whole window is shown mirrored: every
//! shape is reflected about the window's centre line and pointer input is reflected back, so
//! the sidebar, columns, months, menus, scroll bars and dialogs all read from the right. Text is
//! moved, not reflected: each run of text keeps its glyphs (already in visual order, see
//! `locale::ui_text`) and lands where its mirrored box is, and wrapped lines align to the right.
//! Images are moved without being flipped.
//!
//! A text field can't be mirrored that way, because its caret and selection are drawn at
//! positions measured along the text. Fields drawn through [`text_edit`] and [`text_edit_put`] are
//! moved as one block instead, and the pointer is moved back the same way over them, so clicks,
//! the caret and selections stay where the text is.

use std::cell::RefCell;
use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    self, epaint, epaint::ClippedShape, pos2, vec2, Event, LayerId, Pos2, RawInput, Rect, Response,
    Shape, TextureId, Ui,
};

/// A text field: its logical rectangle, and the shapes it drew in its layer.
struct Island {
    rect: Rect,
    layer: LayerId,
    shapes: Range<usize>,
}

#[derive(Default)]
struct Islands {
    /// Fields drawn this frame.
    current: Vec<Island>,
    /// Last frame's field rectangles, used to read this frame's pointer input.
    previous: Vec<Rect>,
}

thread_local! {
    static ISLANDS: RefCell<Islands> = RefCell::default();
}

/// Whether the window is shown mirrored.
pub fn active() -> bool {
    crate::locale::rtl()
}

/// A "back" link's label: ‹ before the text, or › after it when the window is mirrored, so the
/// arrow leads the label and points back either way.
pub fn with_back_arrow(label: &str) -> String {
    if active() {
        format!("{label} ›")
    } else {
        format!("‹ {label}")
    }
}

/// `ui.add(edit)`, kept readable when the window is mirrored, where text starts at the right.
pub fn text_edit(ui: &mut Ui, edit: egui::TextEdit<'_>) -> Response {
    let edit = if active() {
        // Only the horizontal half: `align` would also change the vertical alignment.
        #[allow(deprecated)]
        edit.horizontal_align(egui::Align::Max)
    } else {
        edit
    };
    island(ui, |ui| ui.add(edit))
}

/// `ui.add(edit)` for a date, kept readable when the window is mirrored. Dates are written left to
/// right, so the field keeps its alignment.
pub fn date_edit(ui: &mut Ui, edit: egui::TextEdit<'_>) -> Response {
    island(ui, |ui| ui.add(edit))
}

/// Swaps left and right alignment when the window is mirrored.
pub fn align(align: egui::Align2) -> egui::Align2 {
    if active() {
        align.flipped_x()
    } else {
        align
    }
}

/// `ui.put(rect, edit)`, kept readable when the window is mirrored. The caller chooses the
/// alignment (see [`align`]).
pub fn text_edit_put(ui: &mut Ui, rect: Rect, edit: egui::TextEdit<'_>) -> Response {
    island(ui, |ui| ui.put(rect, edit))
}

fn island(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> Response) -> Response {
    if !active() {
        return add(ui);
    }
    let layer = ui.layer_id();
    let next = |ui: &Ui| {
        ui.ctx()
            .graphics(|g| g.get(layer).map_or(0, |list| list.next_idx().0))
    };
    let start = next(ui);
    let response = add(ui);
    let end = next(ui);
    ISLANDS.with(|islands| {
        islands.borrow_mut().current.push(Island {
            rect: response.rect,
            layer,
            shapes: start..end,
        });
    });
    response
}

/// The sum of the window's left and right edges: x becomes `axis - x`.
fn axis(rect: Rect) -> f32 {
    rect.min.x + rect.max.x
}

/// Reflects this frame's pointer input, before egui sees it.
pub fn mirror_input(ctx: &egui::Context, raw: &mut RawInput) {
    if !active() {
        return;
    }
    let a = axis(raw.screen_rect.unwrap_or_else(|| ctx.viewport_rect()));
    let fields = ISLANDS.with(|islands| islands.borrow().previous.clone());
    let map = |p: &mut Pos2| {
        // Over a text field (where it is shown), move back by the block's shift.
        let field = fields
            .iter()
            .find(|rect| mirror_rect(**rect, a).contains(*p));
        p.x = match field {
            Some(rect) => p.x - (a - rect.min.x - rect.max.x),
            None => a - p.x,
        };
    };
    for event in &mut raw.events {
        match event {
            Event::PointerMoved(p) => map(p),
            Event::PointerButton { pos, .. }
            | Event::Touch { pos, .. }
            | Event::MiddleClickPaste { pos, .. } => map(pos),
            Event::MouseMoved(delta) => delta.x = -delta.x,
            Event::MouseWheel { delta, .. } => delta.x = -delta.x,
            _ => {}
        }
    }
}

/// Reflects everything drawn this frame. Call once, after the whole frame is laid out.
pub fn mirror_output(ctx: &egui::Context) {
    let islands = ISLANDS.with(|islands| {
        let mut islands = islands.borrow_mut();
        let current = std::mem::take(&mut islands.current);
        islands.previous = current.iter().map(|island| island.rect).collect();
        current
    });
    if !active() {
        crate::access::finish_pass(ctx, None, &[]);
        return;
    }
    let a = axis(ctx.viewport_rect());
    let fields: Vec<(Rect, f32)> = islands
        .iter()
        .map(|island| (island.rect, a - island.rect.min.x - island.rect.max.x))
        .collect();
    crate::access::finish_pass(ctx, Some(a), &fields);
    let order: Vec<LayerId> = ctx.memory(|m| m.layer_ids().collect());
    let to_global = ctx.memory(|m| m.to_global.clone());
    ctx.graphics_mut(|g| {
        // A field moves as a block: reflected now, so the reflection below cancels and only the
        // shift remains.
        for island in &islands {
            let shift = a - island.rect.min.x - island.rect.max.x;
            if let Some(list) = g.get_mut(island.layer) {
                for i in island.shapes.clone() {
                    list.mutate_shape(egui::layers::ShapeIdx(i), |clipped| {
                        clipped.shape.translate(vec2(shift, 0.0));
                        mirror_shape(&mut clipped.shape, a);
                        // The field's own clip (its text area) moves with it; a clip from
                        // outside the field (a scroll area) is reflected like everything else.
                        if island.rect.expand(2.0).contains_rect(clipped.clip_rect) {
                            clipped.clip_rect =
                                mirror_rect(clipped.clip_rect.translate(vec2(shift, 0.0)), a);
                        }
                    });
                }
            }
        }
        // Gather every layer in paint order, reflect it, and paint it as one list.
        let mut shapes: Vec<ClippedShape> = g.drain(&order, &to_global);
        for clipped in &mut shapes {
            clipped.clip_rect = mirror_rect(clipped.clip_rect, a);
            mirror_shape(&mut clipped.shape, a);
        }
        let list = g.entry(LayerId::background());
        for clipped in shapes {
            list.add(clipped.clip_rect, clipped.shape);
        }
    });
    ctx.output_mut(|o| {
        if let Some(ime) = &mut o.ime {
            let field = islands
                .iter()
                .find(|island| island.rect.intersects(ime.rect));
            let place = |rect: Rect| match field {
                Some(island) => {
                    rect.translate(vec2(a - island.rect.min.x - island.rect.max.x, 0.0))
                }
                None => mirror_rect(rect, a),
            };
            ime.rect = place(ime.rect);
            ime.cursor_rect = place(ime.cursor_rect);
        }
    });
}

fn mirror_rect(rect: Rect, a: f32) -> Rect {
    if !rect.is_finite() {
        return rect;
    }
    Rect::from_x_y_ranges(a - rect.max.x..=a - rect.min.x, rect.y_range())
}

fn mirror_pos(p: Pos2, a: f32) -> Pos2 {
    pos2(a - p.x, p.y)
}

/// Reflects one shape about `x = a / 2`, keeping text and images readable. Applying it twice
/// gives back the original shape.
fn mirror_shape(shape: &mut Shape, a: f32) {
    match shape {
        Shape::Noop => {}
        Shape::Vec(shapes) => {
            for shape in shapes {
                mirror_shape(shape, a);
            }
        }
        Shape::Circle(circle) => circle.center = mirror_pos(circle.center, a),
        Shape::Ellipse(ellipse) => ellipse.center = mirror_pos(ellipse.center, a),
        Shape::LineSegment { points, .. } => {
            for p in points {
                *p = mirror_pos(*p, a);
            }
        }
        Shape::Path(path) => {
            for p in &mut path.points {
                *p = mirror_pos(*p, a);
            }
        }
        Shape::Band(band) => {
            for point in &mut band.points {
                point.x = a - point.x;
            }
            band.points.reverse();
            band.angle = -band.angle;
        }
        Shape::Clear(rect) => *rect = mirror_rect(*rect, a),
        Shape::Rect(rect) => {
            // A textured rectangle keeps its UVs, so an image moves without flipping.
            rect.rect = mirror_rect(rect.rect, a);
            let r = rect.corner_radius;
            rect.corner_radius = epaint::CornerRadius {
                nw: r.ne,
                ne: r.nw,
                sw: r.se,
                se: r.sw,
            };
            rect.angle = -rect.angle;
        }
        Shape::Text(text) => mirror_text(text, a),
        Shape::Mesh(mesh) => {
            let mesh = Arc::make_mut(mesh);
            if mesh.texture_id == TextureId::default() {
                for v in &mut mesh.vertices {
                    v.pos = mirror_pos(v.pos, a);
                }
            } else {
                // An image: move it, don't flip it.
                let bounds = mesh.calc_bounds();
                let shift = a - bounds.min.x - bounds.max.x;
                for v in &mut mesh.vertices {
                    v.pos.x += shift;
                }
            }
        }
        Shape::QuadraticBezier(bezier) => {
            for p in &mut bezier.points {
                *p = mirror_pos(*p, a);
            }
        }
        Shape::CubicBezier(bezier) => {
            for p in &mut bezier.points {
                *p = mirror_pos(*p, a);
            }
        }
        Shape::Callback(callback) => callback.rect = mirror_rect(callback.rect, a),
    }
}

/// Moves a run of text to its mirrored box without reflecting the glyphs, and aligns wrapped
/// lines to the other edge.
fn mirror_text(text: &mut epaint::TextShape, a: f32) {
    let bounds = text.galley.rect;
    text.pos.x = a - text.pos.x - bounds.min.x - bounds.max.x;
    text.angle = -text.angle;
    // A line can be several rows (one per font run) sharing a y; each line moves as a whole.
    // Rows measure from their first glyph: a row that continues after an earlier widget (in a
    // wrapping layout) starts with leading space, which must not move with it.
    let mut lines: Vec<(f32, f32, f32)> = Vec::new();
    for row in &text.galley.rows {
        let r = row.rect_without_leading_space();
        match lines
            .iter_mut()
            .find(|(y, ..)| (*y - row.pos.y).abs() < 0.5)
        {
            Some((_, left, right)) => {
                *left = left.min(r.min.x);
                *right = right.max(r.max.x);
            }
            None => lines.push((row.pos.y, r.min.x, r.max.x)),
        }
    }
    if lines.len() < 2 {
        return;
    }
    // Right-to-left text arrives in visual order, so wrapping it left to right puts its last
    // words on the first line. Reading order needs the lines the other way up, unless the text
    // continues a line started by an earlier widget.
    let continues = text
        .galley
        .rows
        .first()
        .is_some_and(|row| row.rect_without_leading_space().min.x > row.rect().min.x + 0.5);
    let flip = !continues && text.galley.text().chars().any(is_rtl_letter);
    let mut ys: Vec<(f32, f32)> = Vec::new();
    for row in &text.galley.rows {
        if !ys.iter().any(|(y, _)| (*y - row.pos.y).abs() < 0.5) {
            ys.push((row.pos.y, row.row.size.y));
        }
    }
    ys.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut moved_y = Vec::with_capacity(ys.len());
    let mut y = ys[0].0;
    for &(old, height) in ys.iter().rev() {
        moved_y.push((old, y));
        y += height;
    }
    let galley = Arc::make_mut(&mut text.galley);
    for row in &mut galley.rows {
        let y = row.pos.y;
        if let Some((_, left, right)) = lines.iter().find(|(line, ..)| (*line - y).abs() < 0.5) {
            row.pos.x += bounds.min.x + bounds.max.x - left - right;
        }
        if flip {
            if let Some((_, new)) = moved_y.iter().find(|(old, _)| (*old - y).abs() < 0.5) {
                row.pos.y = *new;
            }
        }
    }
}

/// Hebrew, Arabic, Syriac, Thaana and N'Ko letters, and their presentation forms.
fn is_rtl_letter(c: char) -> bool {
    matches!(c, '\u{0590}'..='\u{08FF}' | '\u{FB1D}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Color32, FontId, Stroke};

    fn same(a: &Shape, b: &Shape) -> bool {
        format!("{a:?}") == format!("{b:?}")
    }

    #[test]
    fn mirroring_twice_gives_back_every_shape() {
        let ctx = egui::Context::default();
        let mut wrapped = None;
        let mut output = ctx.run_pass(RawInput::default(), |ctx| {
            let job = egui::text::LayoutJob::simple(
                "A longer line of text that wraps onto a second, shorter line".into(),
                FontId::proportional(14.0),
                Color32::BLACK,
                120.0,
            );
            wrapped = Some(ctx.fonts_mut(|f| f.layout_job(job)));
        });
        output.textures_delta.clear();
        let galley = wrapped.unwrap();
        assert!(galley.rows.len() > 1);
        let shapes = [
            Shape::rect_filled(
                Rect::from_min_max(pos2(10.0, 5.0), pos2(60.0, 30.0)),
                epaint::CornerRadius {
                    nw: 1,
                    ne: 2,
                    sw: 3,
                    se: 4,
                },
                Color32::RED,
            ),
            Shape::line_segment(
                [pos2(1.0, 2.0), pos2(30.0, 40.0)],
                Stroke::new(1.0, Color32::RED),
            ),
            Shape::circle_filled(pos2(70.0, 20.0), 4.0, Color32::RED),
            Shape::convex_polygon(
                vec![pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(5.0, 8.0)],
                Color32::RED,
                Stroke::NONE,
            ),
            Shape::galley(pos2(40.0, 50.0), galley.clone(), Color32::BLACK),
        ];
        for original in shapes {
            let mut shape = original.clone();
            mirror_shape(&mut shape, 800.0);
            assert!(!same(&shape, &original), "{original:?} didn't move");
            mirror_shape(&mut shape, 800.0);
            assert!(same(&shape, &original), "{original:?}");
        }
    }

    #[test]
    fn text_lands_in_its_mirrored_box_and_wraps_to_the_right() {
        let ctx = egui::Context::default();
        let mut galley = None;
        let mut output = ctx.run_pass(RawInput::default(), |ctx| {
            let job = egui::text::LayoutJob::simple(
                "A longer line of text that wraps onto a second, shorter line".into(),
                FontId::proportional(14.0),
                Color32::BLACK,
                120.0,
            );
            galley = Some(ctx.fonts_mut(|f| f.layout_job(job)));
        });
        output.textures_delta.clear();
        let galley = galley.unwrap();
        let before = galley.rect.translate(vec2(40.0, 50.0));
        let mut shape = Shape::galley(pos2(40.0, 50.0), galley, Color32::BLACK);
        mirror_shape(&mut shape, 800.0);
        let Shape::Text(text) = shape else {
            unreachable!()
        };
        let after = text.galley.rect.translate(text.pos.to_vec2());
        assert!((after.min.x - (800.0 - before.max.x)).abs() < 0.01);
        assert!((after.max.x - (800.0 - before.min.x)).abs() < 0.01);
        // Every line now ends at the box's right edge.
        let mut ends = std::collections::HashMap::new();
        for row in &text.galley.rows {
            let end = ends.entry(row.pos.y.to_bits()).or_insert(f32::MIN);
            *end = end.max(row.rect().max.x);
        }
        for end in ends.values() {
            assert!((end - text.galley.rect.max.x).abs() < 0.01);
        }
    }

    #[test]
    fn wrapped_right_to_left_lines_read_from_the_top() {
        let ctx = egui::Context::default();
        let mut galley = None;
        // Visual order, as `locale::ui_text` hands it over: the first words are at the right.
        let mut output = ctx.run_pass(RawInput::default(), |ctx| {
            let job = egui::text::LayoutJob::simple(
                "שלוש שתיים אחת ארבע חמש שש שבע שמונה תשע עשר".into(),
                FontId::proportional(14.0),
                Color32::BLACK,
                80.0,
            );
            galley = Some(ctx.fonts_mut(|f| f.layout_job(job)));
        });
        output.textures_delta.clear();
        let galley = galley.unwrap();
        let bottom = galley
            .rows
            .iter()
            .map(|row| row.pos.y)
            .fold(f32::MIN, f32::max);
        let last: String = galley
            .rows
            .iter()
            .filter(|row| row.pos.y == bottom)
            .flat_map(|row| row.glyphs.iter().map(|g| g.chr))
            .collect();
        let mut shape = Shape::galley(pos2(0.0, 0.0), galley, Color32::BLACK);
        mirror_shape(&mut shape, 800.0);
        let Shape::Text(text) = shape else {
            unreachable!()
        };
        let top = text
            .galley
            .rows
            .iter()
            .map(|row| row.pos.y)
            .fold(f32::MAX, f32::min);
        let first: String = text
            .galley
            .rows
            .iter()
            .filter(|row| row.pos.y == top)
            .flat_map(|row| row.glyphs.iter().map(|g| g.chr))
            .collect();
        assert_eq!(first, last);
    }

    #[test]
    fn images_move_without_flipping() {
        let rect = Rect::from_min_max(pos2(10.0, 0.0), pos2(30.0, 20.0));
        let mut mesh = epaint::Mesh::with_texture(TextureId::User(7));
        mesh.add_rect_with_uv(
            rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        let mut shape = Shape::mesh(mesh);
        mirror_shape(&mut shape, 100.0);
        let Shape::Mesh(mesh) = shape else {
            unreachable!()
        };
        // The left edge is still where u = 0.
        let left = mesh.vertices.iter().find(|v| v.uv.x == 0.0).unwrap();
        assert_eq!(left.pos.x, 70.0);
        assert_eq!(mesh.calc_bounds().min.x, 70.0);
    }
}
