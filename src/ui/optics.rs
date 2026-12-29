use super::*;
use gpui::{
    Bounds, LineCap, LineJoin, PathBuilder, PathStyle, Pixels, RenderImage, StrokeOptions, canvas,
    point,
};
use image::{Frame, Rgba, RgbaImage};
use objc2::{rc::Retained, runtime::AnyObject};
use objc2_core_image::{CIFilter, CIImage, kCIFormatRGBA8};
use objc2_foundation::{
    NSArray, NSData, NSDictionary, NSNumber, NSPoint, NSRect, NSSize, NSString,
};
use objc2_quartz_core::{CALayer, CATransaction};
use std::sync::Arc;

pub(super) enum Arrow {
    Left,
    Up,
    Right,
    Down,
}

pub(super) fn arrow(direction: Arrow, shaft: bool) -> Div {
    div().flex_none().size(px(16.)).child(
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let p = |x: f32, y: f32| {
                    let (x, y) = match direction {
                        Arrow::Right => (x, y),
                        Arrow::Down => (-y, x),
                        Arrow::Left => (-x, -y),
                        Arrow::Up => (y, -x),
                    };
                    bounds.center() + point(px(x), px(y))
                };
                let mut path =
                    PathBuilder::stroke(px(1.7)).with_style(PathStyle::Stroke(StrokeOptions {
                        line_width: 1.7,
                        line_cap: LineCap::Round,
                        line_join: LineJoin::Round,
                        ..Default::default()
                    }));
                let (tip, tail, half) = if shaft { (6., 1., 5.) } else { (2., -2., 4.) };
                path.move_to(p(tail, -half));
                path.line_to(p(tip, 0.));
                path.line_to(p(tail, half));
                if shaft {
                    path.move_to(p(-6., 0.));
                    path.line_to(p(tip, 0.));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, window.text_style().color);
                }
            },
        )
        .size_full(),
    )
}

// Both the displacement field and the glint follow the same rounded lens surface.
fn surface(width: u32, height: u32, scale: f32) -> (RgbaImage, RgbaImage) {
    let mut rim = RgbaImage::new(width, height);
    let mut offsets = RgbaImage::from_pixel(width, height, Rgba([128, 128, 0, 255]));
    let radius = width.min(height) as f32 * 0.5;
    let bevel = 6. * scale;
    for (x, y, pixel) in rim.enumerate_pixels_mut() {
        let (u, v) = (x as f32 + 0.5, y as f32 + 0.5);
        let dx = u - u.clamp(radius, width as f32 - radius);
        let dy = v - v.clamp(radius, height as f32 - radius);
        let distance = (dx * dx + dy * dy).sqrt();
        let inset = radius - distance;
        if inset <= -0.5 || inset >= bevel || distance == 0. {
            continue;
        }
        // Integrate coverage over one device pixel, including centres just outside the arc.
        let coverage = (inset + 0.5).min(1.);
        let (nx, ny) = (dx / distance, dy / distance);
        let slope = 1. - inset.max(0.) / bevel;
        // Fade refraction to zero at the silhouette so the filter doesn't resample the outer edge.
        let fade = (inset / scale).clamp(0., 1.);
        let bend = (slope.asin() - (slope / 1.5).asin()).sin() * fade;
        offsets.put_pixel(
            x,
            y,
            Rgba([
                (128. - 127. * nx * bend).round() as u8,
                (128. + 127. * ny * bend).round() as u8,
                0,
                255,
            ]),
        );
        let light = -0.63 * nx - 0.77 * ny;
        let edge = (scale + 0.5 - inset).clamp(0., 1.);
        let glint = 0.15 + 0.64 * light.abs().powi(5) + 0.13 * light;
        let inner = -0.18 * light * (4. * slope * (1. - slope)).powi(2);
        let reflection = edge * glint + (1. - edge) * inner;
        let shade = if reflection > 0. { 255 } else { 0 };
        *pixel = Rgba([
            shade,
            shade,
            shade,
            (255. * reflection.abs() * coverage).round() as u8,
        ]);
    }
    (rim, offsets)
}

fn displacement(map: &RgbaImage, scale: f32) -> Option<Retained<CIFilter>> {
    let size = NSSize::new(map.width().into(), map.height().into());
    let bytes = NSData::with_bytes(map.as_raw());
    // The map is RGBA8 data, not a colour-managed photograph.
    let image = unsafe {
        CIImage::imageWithBitmapData_bytesPerRow_size_format_colorSpace(
            &bytes,
            map.width() as usize * 4,
            size,
            kCIFormatRGBA8,
            None,
        )
    };
    let strength = NSNumber::new_f32(9. * scale);
    let params = NSDictionary::<NSString, AnyObject>::from_slices(
        &[
            &*NSString::from_str("inputDisplacementImage"),
            &*NSString::from_str("inputScale"),
        ],
        &[&image, &strength],
    );
    // CIDisplacementDistortion accepts a CIImage and an NSNumber. CA supplies inputImage.
    unsafe {
        CIFilter::filterWithName_withInputParameters(
            &NSString::from_str("CIDisplacementDistortion"),
            Some(&params),
        )
    }
}

struct Lens {
    size: gpui::Size<Pixels>,
    scale: f32,
    rim: Arc<RenderImage>,
    layer: Option<Retained<CALayer>>,
}

impl Drop for Lens {
    fn drop(&mut self) {
        if let Some(layer) = &self.layer {
            layer.removeFromSuperlayer();
        }
    }
}

impl Lens {
    fn new(size: gpui::Size<Pixels>, scale: f32, window: &Window) -> Self {
        let (rim, map) = surface(
            (f32::from(size.width) * scale).round() as u32,
            (f32::from(size.height) * scale).round() as u32,
            scale,
        );
        let layer = native::view(window)
            .and_then(|view| view.layer())
            .and_then(|parent| {
                let filter = displacement(&map, scale)?;
                let layer = CALayer::layer();
                layer.setContentsScale(scale.into());
                layer.setCornerRadius(f32::from(size.height) as f64 / 2.);
                layer.setMasksToBounds(true);
                layer.setAllowsEdgeAntialiasing(true);
                let filters = NSArray::<AnyObject>::from_slice(&[&filter]);
                // Apply the filter to the composited button, not its parent or the entire window.
                unsafe { layer.setBackgroundFilters(Some(&filters)) };
                parent.addSublayer(&layer);
                Some(layer)
            });
        Self {
            size,
            scale,
            rim: Arc::new(RenderImage::new([Frame::new(rim)])),
            layer,
        }
    }

    fn paint(&self, bounds: Bounds<Pixels>, window: &mut Window) {
        if let Some(layer) = &self.layer
            && let Some(parent) = layer.superlayer()
        {
            let y = if parent.isGeometryFlipped() {
                f32::from(bounds.top()) as f64
            } else {
                parent.bounds().size.height - f32::from(bounds.bottom()) as f64
            };
            let frame = NSRect::new(
                NSPoint::new(f32::from(bounds.left()) as f64, y),
                NSSize::new(
                    f32::from(bounds.size.width) as f64,
                    f32::from(bounds.size.height) as f64,
                ),
            );
            if layer.frame() != frame {
                CATransaction::begin();
                CATransaction::setDisableActions(true);
                layer.setFrame(frame);
                CATransaction::commit();
            }
        }
        if let Err(error) =
            window.paint_image(bounds, bounds, px(0.).into(), self.rim.clone(), 0, false)
        {
            eprintln!("Could not paint the glass highlight: {error}");
        }
    }
}

pub(super) fn capsule() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |bounds, _, window, cx| {
            if *cx.global::<Effect>() != Effect::Glass
                || bounds.size.width <= px(0.)
                || bounds.size.height <= px(0.)
            {
                return;
            }
            let scale = window.scale_factor();
            let clip = window.content_mask().bounds;
            window.with_global_id("lens".into(), |id, window| {
                window.with_element_state(id, |lens: Option<Lens>, window| {
                    let lens = lens
                        .filter(|l| l.size == bounds.size && l.scale == scale)
                        .unwrap_or_else(|| Lens::new(bounds.size, scale, window));
                    if let Some(layer) = &lens.layer {
                        let clipped = bounds.intersect(&clip) != bounds;
                        if layer.isHidden() != clipped {
                            layer.setHidden(clipped);
                        }
                    }
                    lens.paint(bounds, window);
                    ((), lens)
                })
            });
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rounded_edge_has_partial_coverage_outside_the_pixel_centres() {
        for scale in [1u32, 2] {
            let (rim, map) = surface(112 * scale, 34 * scale, scale as f32);
            let r = 17 * scale;
            let mut covered = 0;
            for x in 0..r {
                for y in 0..r {
                    let distance = (x as f32 + 0.5 - r as f32).hypot(y as f32 + 0.5 - r as f32);
                    let outside = distance - r as f32;
                    if (0.05..0.4).contains(&outside) {
                        assert!((1..128).contains(&rim[(x, y)][3]));
                        assert_eq!(map[(x, y)].0, [128, 128, 0, 255]);
                        covered += 1;
                    }
                }
            }
            assert!(covered > 0);
        }
    }

    #[test]
    fn refraction_is_confined_to_the_bevel_and_reverses_across_the_button() {
        let (rim, map) = surface(180, 68, 2.);
        for (x, y) in [(0, 0), (90, 34), (90, 14), (165, 34)] {
            assert_eq!(map[(x, y)].0, [128, 128, 0, 255]);
            assert_eq!(rim[(x, y)][3], 0);
        }
        assert!(map[(0, 34)][0] > 128 && map[(179, 34)][0] < 128);
        assert!(map[(90, 0)][1] < 128 && map[(90, 67)][1] > 128);
        assert!(rim[(90, 0)][3] > 50);
        assert!(displacement(&map, 2.).is_some());
    }
}
