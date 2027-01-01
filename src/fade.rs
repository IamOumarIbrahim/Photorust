//! Edit > Fade: weakens the last change to the active layer's pixels. No GUI code.
use crate::canvas::{Layer, composite_layers, mix};
use crate::style::BlendMode;

/// The pixels `opacity` of the way from `before` to `after`, combined in `mode`.
pub fn faded(size: (u32, u32), before: &[u8], after: &[u8], opacity: f32, mode: BlendMode) -> Vec<u8> {
    let opaque = |pixels: &[u8]| {
        let mut layer = Layer::new_transparent(String::new(), String::new(), size.0, size.1);
        layer.pixels.copy_from_slice(pixels);
        layer.pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p[3] = 255);
        layer
    };
    let mut top = opaque(after);
    top.style.blend = mode;
    let blended = composite_layers(size.0, size.1, &[opaque(before), top]);
    let mut out = before.to_vec();
    for ((out, new), after) in out.as_chunks_mut::<4>().0.iter_mut().zip(blended.as_chunks::<4>().0).zip(after.as_chunks::<4>().0) {
        mix(out, &[new[0], new[1], new[2], after[3]], opacity);
    }
    out
}
