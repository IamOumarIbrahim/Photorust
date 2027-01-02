//! Controls of the adjustments that are more than plain sliders, shared by the
//! dialogs and the Properties panel.
use eframe::egui::{self, Color32, Sense, Stroke};

use crate::filters::Filter;
use crate::gradient::GradientStyle;

/// Photoshop's Photo Filter list.
const PHOTO_FILTERS: [(&str, [u8; 3]); 20] = [
    ("Warming Filter (85)", [236, 138, 0]),
    ("Warming Filter (LBA)", [250, 150, 0]),
    ("Warming Filter (81)", [235, 177, 19]),
    ("Cooling Filter (80)", [0, 109, 255]),
    ("Cooling Filter (LBB)", [0, 93, 255]),
    ("Cooling Filter (82)", [0, 181, 255]),
    ("Red", [234, 26, 26]),
    ("Orange", [243, 132, 23]),
    ("Yellow", [249, 227, 28]),
    ("Green", [25, 201, 25]),
    ("Cyan", [29, 203, 234]),
    ("Blue", [29, 53, 234]),
    ("Violet", [155, 29, 234]),
    ("Magenta", [227, 24, 227]),
    ("Sepia", [172, 122, 51]),
    ("Deep Red", [255, 0, 0]),
    ("Deep Blue", [0, 34, 205]),
    ("Deep Emerald", [0, 140, 0]),
    ("Deep Yellow", [255, 213, 0]),
    ("Underwater", [0, 193, 177]),
];

/// Black & White rows: name and the color at the light end of its track.
const MIX: [(&str, [u8; 3]); 6] = [
    ("Reds", [230, 40, 40]),
    ("Yellows", [230, 220, 40]),
    ("Greens", [40, 200, 60]),
    ("Cyans", [40, 220, 220]),
    ("Blues", [50, 70, 230]),
    ("Magentas", [220, 40, 220]),
];

/// Draws the filter's controls. True when an edit starts, which is where an
/// undo step belongs.
pub(crate) fn controls(ui: &mut egui::Ui, filter: &mut Filter) -> bool {
    let mut started = false;
    let mut seen = |r: egui::Response| started |= r.drag_started() || r.clicked() || (r.changed() && !r.dragged());
    let mut tint_switched = None;
    match filter {
        Filter::BlackWhiteMix(mix) | Filter::BlackWhiteTint(mix, _) => {
            for ((name, color), value) in MIX.into_iter().zip(&mut *mix) {
                ui.horizontal(|ui| {
                    ui.label(name);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        seen(ui.add(egui::DragValue::new(value).range(-200..=300)));
                    });
                });
                seen(track(ui, color, value));
            }
            let mix = *mix;
            let mut on = matches!(filter, Filter::BlackWhiteTint(..));
            let switch = ui.checkbox(&mut on, "Tint");
            if switch.changed() {
                tint_switched = Some(if on { Filter::BlackWhiteTint(mix, Filter::TINT) } else { Filter::BlackWhiteMix(mix) });
            }
            seen(switch);
            if let Filter::BlackWhiteTint(_, tint) = filter {
                seen(ui.horizontal(|ui| {
                    let r = ui.color_edit_button_srgb(tint);
                    ui.label("Tint color");
                    r
                }).inner);
            }
        }
        Filter::PhotoFilterColor(color, density, preserve) => {
            let name = PHOTO_FILTERS.iter().find(|f| f.1 == *color).map_or("Custom", |f| f.0);
            let before = *color;
            egui::ComboBox::from_label("Filter").selected_text(name).show_ui(ui, |ui| {
                for (name, preset) in PHOTO_FILTERS {
                    ui.selectable_value(color, preset, name);
                }
            });
            let picked = ui.horizontal(|ui| {
                let r = ui.color_edit_button_srgb(color);
                ui.label("Color");
                r
            });
            if *color != before || picked.inner.changed() {
                started = true;
            }
            let r = ui.add(egui::Slider::new(density, 0..=100).suffix("%").text("Density"));
            started |= r.drag_started() || (r.changed() && !r.dragged());
            started |= ui.checkbox(preserve, "Preserve Luminosity").changed();
        }
        Filter::MinimumShaped(tenths, round) => {
            let mut radius = *tenths as f32 / 10.0;
            ui.horizontal(|ui| {
                ui.label("Radius:");
                seen(ui.add(egui::DragValue::new(&mut radius).range(0.2..=20.0).speed(0.1).fixed_decimals(1)));
                ui.label("Pixels");
            });
            ui.spacing_mut().slider_width = 250.0;
            seen(ui.add(egui::Slider::new(&mut radius, 0.2..=20.0).show_value(false)));
            *tenths = (radius * 10.0).round() as u32;
            ui.horizontal(|ui| {
                ui.label("Preserve:");
                let before = *round;
                let mut changed = egui::ComboBox::from_id_salt("minimum_preserve").selected_text(if *round { "Roundness" } else { "Squareness" }).show_ui(ui, |ui| {
                    ui.selectable_value(round, false, "Squareness");
                    ui.selectable_value(round, true, "Roundness");
                }).response;
                if *round != before {
                    changed.mark_changed();
                }
                seen(changed);
            });
        }
        Filter::GradientFill(from, to, style, angle, scale, reverse) => {
            ui.horizontal(|ui| {
                ui.label("Gradient:");
                seen(ui.color_edit_button_srgb(from));
                seen(ui.color_edit_button_srgb(to));
            });
            let before = *style;
            let name = GradientStyle::ALL.iter().find(|s| s.0 == *style).map_or("Linear", |s| s.1);
            egui::ComboBox::from_label("Style").selected_text(name).show_ui(ui, |ui| {
                for (value, name) in GradientStyle::ALL {
                    ui.selectable_value(style, value, name);
                }
            });
            seen(ui.add(egui::Slider::new(angle, -180..=180).suffix("°").text("Angle")));
            seen(ui.add(egui::Slider::new(scale, 10..=150).suffix("%").text("Scale")));
            seen(ui.checkbox(reverse, "Reverse"));
            started |= *style != before;
            if ui.button("Add stops and dither").clicked() {
                tint_switched = Some(Filter::GradientRamp(crate::gradient::Ramp {
                    style: *style,
                    angle: *angle,
                    scale: *scale,
                    reverse: *reverse,
                    ..crate::gradient::Ramp::two(*from, *to)
                }));
                started = true;
            }
        }
        Filter::GradientRamp(ramp) => {
            let mut remove = None;
            let count = usize::from(ramp.count.min(8));
            for (i, stop) in ramp.stops[..count].iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let mut color = [stop[1], stop[2], stop[3]];
                    seen(ui.color_edit_button_srgb(&mut color));
                    stop[1..4].copy_from_slice(&color);
                    seen(ui.add(egui::DragValue::new(&mut stop[0]).range(0..=100).suffix("%").prefix("at ")));
                    seen(ui.add(egui::DragValue::new(&mut stop[4]).range(0..=100).suffix("%").prefix("opacity ")));
                    let r = ui.add_enabled(count > 2, egui::Button::new("\u{2715}")).on_hover_text("Remove stop");
                    if r.clicked() {
                        remove = Some(i);
                        seen(r);
                    }
                });
            }
            if let Some(i) = remove {
                ramp.stops.copy_within(i + 1.., i);
                ramp.count -= 1;
            }
            let r = ui.add_enabled(count < 8, egui::Button::new("Add Stop"));
            if r.clicked() {
                seen(r);
                let mut new = ramp.stops[count - 1];
                new[0] = 50;
                ramp.stops[count] = new;
                ramp.count += 1;
            }
            let before = ramp.style;
            let name = GradientStyle::ALL.iter().find(|s| s.0 == ramp.style).map_or("Linear", |s| s.1);
            egui::ComboBox::from_label("Style").selected_text(name).show_ui(ui, |ui| {
                for (value, name) in GradientStyle::ALL {
                    ui.selectable_value(&mut ramp.style, value, name);
                }
            });
            seen(ui.add(egui::Slider::new(&mut ramp.angle, -180..=180).suffix("°").text("Angle")));
            seen(ui.add(egui::Slider::new(&mut ramp.scale, 10..=150).suffix("%").text("Scale")));
            seen(ui.checkbox(&mut ramp.reverse, "Reverse"));
            seen(ui.checkbox(&mut ramp.dither, "Dither"));
            started |= ramp.style != before;
        }
        _ => {}
    }
    if let Some(switched) = tint_switched {
        *filter = switched;
    }
    started
}

/// A dark-to-color track with a triangle for a value from -200 to 300.
fn track(ui: &mut egui::Ui, color: [u8; 3], value: &mut i16) -> egui::Response {
    let width = ui.available_width().min(250.0);
    let (r, mut response) = ui.allocate_exact_size(egui::vec2(width, 16.0), Sense::click_and_drag());
    if let Some(p) = response.interact_pointer_pos() {
        let new = (((p.x - r.left()) / r.width()).clamp(0.0, 1.0) * 500.0 - 200.0).round() as i16;
        if new != *value {
            *value = new;
            response.mark_changed();
        }
    }
    const STEPS: usize = 32;
    for i in 0..STEPS {
        let t = i as f32 / (STEPS - 1) as f32;
        let shade = Color32::from_rgb((f32::from(color[0]) * t) as u8, (f32::from(color[1]) * t) as u8, (f32::from(color[2]) * t) as u8);
        let x = r.left() + r.width() * i as f32 / STEPS as f32;
        ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(x, r.top() + 3.0), egui::vec2(r.width() / STEPS as f32 + 0.5, 4.0)), 0.0, shade);
    }
    let x = r.left() + (f32::from(*value) + 200.0) / 500.0 * r.width();
    let points = vec![egui::pos2(x, r.top() + 7.0), egui::pos2(x + 5.0, r.bottom()), egui::pos2(x - 5.0, r.bottom())];
    ui.painter().add(egui::Shape::convex_polygon(points, Color32::WHITE, Stroke::new(1.0_f32, Color32::from_gray(60))));
    response
}
