use photorust::canvas::{Layer, composite_layers};
use photorust::style::{BlendMode, StrokePosition};

const W: usize = 40;

/// White 40x40 background with a square of `color` on canvas pixels 10..20.
fn scene(color: [u8; 4]) -> Vec<Layer> {
    let back = Layer::new_filled("a".into(), "back".into(), 40, 40, [255; 4]);
    let mut top = Layer::new_transparent("b".into(), "top".into(), 40, 40);
    for y in 10..20 {
        for x in 10..20 {
            top.set_pixel(x, y, color);
        }
    }
    vec![back, top]
}

fn px(layers: &[Layer], x: usize, y: usize) -> [u8; 3] {
    let out = composite_layers(40, 40, layers);
    <[u8; 3]>::try_from(&out[(y * W + x) * 4..][..3]).unwrap()
}

#[test]
fn test_blend_multiply_over_gray_darkens() {
    let mut l = scene([128, 128, 128, 255]);
    l[0].clear([128, 128, 128, 255]);
    l[1].style.blend = BlendMode::Multiply;
    assert_eq!(px(&l, 15, 15), [64, 64, 64]);
    assert_eq!(px(&l, 5, 5), [128, 128, 128]);
}

#[test]
fn test_fill_opacity_zero_hides_pixels_but_not_stroke() {
    let mut l = scene([0, 0, 255, 255]);
    l[1].style.fill_opacity = 0.0;
    l[1].style.stroke.enabled = true;
    l[1].style.stroke.color = [255, 0, 0];
    assert_eq!(px(&l, 15, 15), [255, 255, 255]);
    // 3 px outside: columns 7, 8, 9 are red, column 6 is not.
    assert_eq!(px(&l, 7, 15), [255, 0, 0]);
    assert_eq!(px(&l, 9, 15), [255, 0, 0]);
    assert_eq!(px(&l, 6, 15), [255, 255, 255]);
}

#[test]
fn test_stroke_inside_stays_inside() {
    let mut l = scene([0, 0, 255, 255]);
    l[1].style.stroke.enabled = true;
    l[1].style.stroke.position = StrokePosition::Inside;
    l[1].style.stroke.color = [255, 0, 0];
    assert_eq!(px(&l, 9, 15), [255, 255, 255]);
    assert_eq!(px(&l, 12, 15), [255, 0, 0]);
    assert_eq!(px(&l, 13, 15), [0, 0, 255]);
}

#[test]
fn test_color_overlay_recolors_only_the_shape() {
    let mut l = scene([0, 0, 255, 255]);
    l[1].style.color_overlay.enabled = true;
    assert_eq!(px(&l, 15, 15), [255, 0, 0]);
    assert_eq!(px(&l, 25, 15), [255, 255, 255]);
}

#[test]
fn test_drop_shadow_falls_away_from_the_light() {
    let mut l = scene([0, 0, 255, 255]);
    let s = &mut l[1].style.drop_shadow;
    (s.enabled, s.angle, s.distance, s.size, s.opacity) = (true, 180.0, 5.0, 0.0, 1.0);
    assert_eq!(px(&l, 22, 15), [0, 0, 0]);
    assert_eq!(px(&l, 8, 15), [255, 255, 255]);
    assert_eq!(px(&l, 15, 15), [0, 0, 255]);
}

#[test]
fn test_inner_shadow_darkens_the_lit_edge_only() {
    let mut l = scene([0, 0, 255, 255]);
    let s = &mut l[1].style.inner_shadow;
    (s.enabled, s.angle, s.distance, s.size, s.opacity) = (true, 180.0, 3.0, 0.0, 1.0);
    assert_eq!(px(&l, 11, 15), [0, 0, 0]);
    assert_eq!(px(&l, 18, 15), [0, 0, 255]);
    assert_eq!(px(&l, 22, 15), [255, 255, 255]);
}

#[test]
fn test_unchecked_channel_keeps_the_value_below() {
    let mut l = scene([0, 0, 0, 255]);
    l[1].style.channels = [false, true, true];
    assert_eq!(px(&l, 15, 15), [255, 0, 0]);
}

#[test]
fn test_blend_if_hides_values_outside_the_range() {
    let mut l = scene([200, 200, 200, 255]);
    l[1].style.this_range = [0, 199];
    assert_eq!(px(&l, 15, 15), [255, 255, 255]);
    l[1].style.this_range = [200, 200];
    assert_eq!(px(&l, 15, 15), [200, 200, 200]);
    l[1].style.under_range = [0, 254];
    assert_eq!(px(&l, 15, 15), [255, 255, 255]);
}

#[test]
fn test_layer_partly_outside_the_canvas_is_clipped() {
    let mut l = scene([0, 0, 255, 255]);
    l[1].x = -15;
    l[1].style.color_overlay.enabled = true;
    assert_eq!(px(&l, 2, 15), [255, 0, 0]);
    assert_eq!(px(&l, 30, 15), [255, 255, 255]);
}
