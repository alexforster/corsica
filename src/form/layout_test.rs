// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::*;
use crate::column;
use crate::*;
fn leaf() -> Label<()> {
    Label::new(|_| String::new())
}

fn layout(group: Container<()>) -> Layout {
    Layout::mount(group.into()).0
}

fn measured(preferred: [f32; 2], usable: [f32; 2]) -> LeafMeasurement {
    LeafMeasurement { preferred, usable }
}

fn frame(x: f32, y: f32, width: f32, height: f32) -> Frame {
    Frame { x, y, width, height }
}

#[test]
fn minimum_reserves_equal_outer_shares_for_nested_fills() {
    let row = row![leaf().width(Size::Fill), leaf().width(Size::Fill), leaf().width(Size::Points(12.))]
        .width(Size::Fill)
        .gap(3.)
        .padding(4.);
    let mut layout = layout(column![row, leaf()].gap(4.).padding(5.));
    let measurements = [
        measured([180., 20.], [80., 20.]),
        measured([200., 18.], [120., 18.]),
        measured([30., 10.], [30., 10.]),
        measured([90., 14.], [90., 14.]),
    ];
    let spacing = Theme::default().spacing;
    let minimum = layout.minimum(&measurements, &spacing);
    assert_eq!(minimum, [276., 56.]);
    let frames = layout.frames(minimum, &measurements, &spacing);
    assert_eq!([frames[0].width, frames[1].width, frames[2].width], [120., 120., 12.]);
    assert_eq!(frames[3].y + frames[3].height, minimum[1] - 5.);
}

#[test]
fn a_natural_group_keeps_its_intrinsic_minimum_even_when_its_children_can_shrink() {
    let toolbar = row![leaf().width(Size::Fill), leaf().width(Size::Fill)];
    let mut layout = layout(column![toolbar]);
    let spacing = Theme::default().spacing;
    let measurements = [measured([200., 20.], [100., 20.]), measured([80., 20.], [40., 20.])];
    let minimum = layout.minimum(&measurements, &spacing);
    assert_eq!(minimum, [280., 20.]);
    let frames = layout.frames(minimum, &measurements, &spacing);
    assert_eq!(frames[1].x + frames[1].width, minimum[0]);
}

#[test]
fn minimum_clips_to_fixed_boxes_rounds_up_and_omits_trailing_gaps() {
    let child = column![leaf()].width(Size::Points(40.));
    let mut layout = layout(row![child].gap(99.));
    let measurements = [measured([100., 19.25], [100., 19.25])];
    assert_eq!(layout.minimum(&measurements, &Theme::default().spacing), [40., 20.]);
}

#[test]
fn reflow_accumulates_parent_offsets_after_resize_and_remeasurement() {
    let row = row![leaf(), leaf(), leaf()].align_cross(Align::Center);
    let mut layout = layout(column![row, leaf()].align_main(Align::End).align_cross(Align::End));
    let spacing = Theme::default().spacing;
    let mut measurements = [[30., 10.], [80., 20.], [40., 30.], [120., 15.]].map(|size| measured(size, size));
    assert_eq!(layout.frames([300., 100.], &measurements, &spacing)[1], frame(180., 60., 80., 20.));
    let available = [400.5, 160.5];
    assert_eq!(layout.frames(available, &measurements, &spacing)[1], frame(280.5, 120.5, 80., 20.));
    measurements[1].preferred[0] = 110.;
    assert_eq!(
        layout.frames(available, &measurements, &spacing),
        [
            frame(220.5, 125.5, 30., 10.),
            frame(250.5, 120.5, 110., 20.),
            frame(360.5, 115.5, 40., 30.),
            frame(280.5, 145.5, 120., 15.)
        ]
    );
}

#[test]
fn padding_is_inside_fixed_boxes_and_does_not_bias_sibling_fills() {
    let item = |padding: f32, width| {
        column![leaf().width(Size::Fill).height(Size::Fill)].padding(padding).width(width).height(Size::Fill)
    };
    let mut layout = layout(row![item(9., Size::Points(4.)), item(8., Size::Fill), item(0., Size::Fill)]);
    let measurements = [[120., 2.], [12., 7.], [22., 3.]].map(|usable| measured([120., 80.], usable));
    let spacing = Theme::default().spacing;
    assert_eq!(layout.minimum(&measurements, &spacing), [60., 23.]);
    assert_eq!(
        layout.frames([84., 30.], &measurements, &spacing),
        [frame(9., 9., 0., 12.), frame(12., 8., 24., 14.), frame(44., 0., 40., 30.)]
    );
    assert_eq!(
        layout.frames([4., 4.], &measurements, &spacing),
        [frame(9., 9., 0., 0.), frame(12., 8., 0., 0.), frame(4., 0., 0., 4.)]
    );
}

#[test]
fn negative_or_nonfinite_point_literals_contribute_zero() {
    for invalid in [-3., f32::INFINITY, f32::NEG_INFINITY, f32::NAN] {
        let mut layout = layout(
            row![leaf().width(Size::Points(invalid)).height(Size::Points(invalid)), leaf()]
                .padding(invalid)
                .gap(invalid),
        );
        assert_eq!(
            layout.frames([80., 30.], &[measured([20., 10.], [20., 10.]); 2], &Theme::default().spacing),
            [frame(0., 0., 0., 0.), frame(0., 0., 20., 10.)]
        );
    }
}

#[test]
fn changing_spacing_tokens_reflows_nested_groups_without_rescaling_literal_insets() {
    let row =
        row![leaf().width(Size::Fill), leaf().width(Size::Points(32.))].padding(2.).gap(Space::Small).width(Size::Fill);
    let mut layout = layout(column![row].padding(Space::Large));
    let measurements = [measured([80., 16.], [40., 16.]), measured([60., 20.], [60., 20.])];
    for (small, large, x, width) in [(4., 10., 12., 52.), (2., 4., 6., 66.)] {
        let spacing = Spacing { small, medium: 8., large };
        assert_eq!(layout.minimum(&measurements, &spacing), [72. + small + 2. * x, 20. + 2. * x]);
        let frames = layout.frames([112., 100.], &measurements, &spacing);
        assert_eq!((frames[0].x, frames[0].width), (x, width));
        assert_eq!(frames[1].x - (x + width), small);
    }
}
