// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::error;

use super::*;

#[test]
fn changing_caption_ink_reuses_the_measured_multiline_glyph_positions() {
    let mut fonts = textlayout::FontCollection::new();
    fonts.set_default_font_manager(skia::FontMgr::new(), Some("Helvetica Neue"));
    let mut text_style = textlayout::TextStyle::new();
    text_style.set_font_families(&["Helvetica Neue"]).set_font_size(13.).set_color(skia::Color::RED);
    let mut style = textlayout::ParagraphStyle::new();
    style.set_text_style(&text_style).set_text_align(textlayout::TextAlign::Left);
    let text = "office a\u{308}\nאבג 123";
    let caption = Caption::new(text, 13., &fonts);
    let mut reference = textlayout::ParagraphBuilder::new(&style, fonts).add_text(text).build();
    reference.layout(f32::INFINITY);
    assert_eq!((caption.width, caption.height), (reference.max_intrinsic_width(), reference.height()));

    let width = caption.width.ceil() as i32 + 8;
    let height = caption.height.ceil() as i32 + 8;
    let mut raster = skia::surfaces::raster_n32_premul((3 * width, height)).unwrap();
    let canvas = raster.canvas();
    canvas.clear(skia::Color::TRANSPARENT);
    reference.paint(canvas, (4., 4.));
    caption.paint(canvas, [width as f32 + 4., 4.], skia::Color::RED);
    caption.paint(canvas, [(2 * width) as f32 + 4., 4.], skia::Color::BLUE);
    let pixels = raster.peek_pixels().unwrap();
    let mut drawn = false;
    for y in 0..height {
        for x in 0..width {
            let before = pixels.get_color((x, y));
            let cached = pixels.get_color((width + x, y));
            assert_eq!(before, cached, "glyph changed at ({x}, {y})");
            let after = pixels.get_color((2 * width + x, y));
            if before.a() > 64 {
                drawn = true;
                assert!(before.r() > before.b() && after.b() > after.r());
            }
        }
    }
    assert!(drawn);
}

#[test]
fn only_confirmed_metal_access_revocation_stops_scheduling_retries() {
    // SAFETY: Metal publishes a non-null NSError domain string for command buffers.
    let metal_domain = unsafe { metal::MTLCommandBufferErrorDomain };
    let command_error = |domain: &ns::NSErrorDomain, code: metal::MTLCommandBufferError| {
        // SAFETY: No user-info dictionary is supplied.
        unsafe { ns::NSError::errorWithDomain_code_userInfo(domain, code.0 as isize, None) }
    };
    let revoked = metal::MTLCommandBufferError::AccessRevoked;
    for cause in [
        None,
        Some(command_error(metal_domain, metal::MTLCommandBufferError::Timeout)),
        Some(command_error(ns::ns_string!("UnrelatedErrorDomain"), revoked)),
    ] {
        assert_eq!(Drawing::failed_schedule(cause).unwrap(), DrawResult::Retry);
    }

    let cause = command_error(metal_domain, revoked);
    let fatal = Drawing::failed_schedule(Some(cause.clone())).unwrap_err();
    let source = error::Error::source(&fatal).unwrap().downcast_ref::<ns::NSError>().unwrap();
    assert!(std::ptr::eq(source, &*cause), "the original Metal error must survive");
}
