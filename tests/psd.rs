use photorust::canvas::Layer;
use photorust::mask::Mask;
use photorust::style::BlendMode;

#[test]
fn psd_round_trip_keeps_layers_masks_and_groups() {
    let background = Layer::new_filled("layer-1".into(), "Background".into(), 4, 3, [10, 20, 30, 255]);
    let mut inside = Layer::new_filled("layer-2".into(), "طبقة".into(), 2, 2, [200, 100, 50, 128]);
    (inside.x, inside.y, inside.opacity, inside.visible) = (-1, 1, 0.2, false);
    inside.style.blend = BlendMode::Multiply;
    inside.parent = Some("layer-3".into());
    inside.mask = Some(Box::new(Mask::filled(4, 3, 77)));
    let mut group = Layer::new_transparent("layer-3".into(), "Group 1".into(), 0, 0);
    group.group = true;

    let bytes = photorust::psd::write(4, 3, &[background, inside, group], &[0; 48]);
    let (w, h, layers) = photorust::psd::read(&bytes).unwrap();
    assert_eq!((w, h, layers.len()), (4, 3, 3));
    assert_eq!(layers[0].pixels[..4], [10, 20, 30, 255]);
    let l = &layers[1];
    assert_eq!((l.name.as_str(), l.x, l.y, l.width, l.visible), ("طبقة", -1, 1, 2, false));
    assert_eq!((l.style.blend, (l.opacity * 100.0).round()), (BlendMode::Multiply, 20.0));
    assert_eq!(l.pixels[..4], [200, 100, 50, 128]);
    assert_eq!(l.mask.as_ref().unwrap().data, vec![77; 12]);
    assert!(layers[2].group);
    assert_eq!(l.parent.as_deref(), Some(layers[2].id.as_str()));
    assert!(layers[0].parent.is_none());
}

#[test]
fn damaged_psd_is_an_error_not_a_crash() {
    let background = Layer::new_filled("layer-1".into(), "Background".into(), 4, 3, [1, 2, 3, 255]);
    let bytes = photorust::psd::write(4, 3, &[background], &[0; 48]);
    // The last 50 bytes are the merged preview, which a layered file does not need.
    for cut in 0..bytes.len() - 50 {
        assert!(photorust::psd::read(&bytes[..cut]).is_err(), "{cut}");
    }
}
