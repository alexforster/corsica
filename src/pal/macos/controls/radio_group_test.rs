// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::*;
use crate::form::Frame;

#[test]
fn radio_hits_only_visible_rows_not_the_header_or_extra_space() {
    let layout = RadioLayout::from_style(&crate::Theme::default().choice);
    let group = Frame { x: 6.5, y: 8.25, width: 99.0, height: layout.preferred_height(1) + 3.5 };
    let first = layout.option_frame(group, 0);
    let last = layout.option_frame(group, 1);
    assert_eq!(last.height, 3.5);
    assert_eq!(layout.option_frame(group, 2).height, 0.0);
    let hit = |x, y| layout.hit(group, 3, x, y);
    assert_eq!(hit(first.x, first.y - 0.25), None);
    assert_eq!(hit(first.x, first.y), Some(0));
    assert_eq!(hit(last.x, last.y), Some(1));
    assert_eq!(hit(last.x + last.width, last.y), None);
    assert_eq!(hit(last.x, last.y + last.height), None);
    assert_eq!(layout.hit(group, 1, last.x, last.y), None);
    assert_eq!(layout.hit(group, 0, first.x, first.y), None);
}
