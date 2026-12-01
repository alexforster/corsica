// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::element;
use crate::Space;

/// Positions children along the main or cross axis of a container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// Align to the leading edge.
    Start,
    /// Center within the available space.
    Center,
    /// Align to the trailing edge.
    End,
}

#[derive(Clone, Copy)]
pub enum Direction {
    Row,
    Column,
}

/// A row or column. Both axes default to start alignment, with no gap or padding.
/// A nested toolbar row needs `.width(Size::Fill)` to span its parent column; a fill on
/// a child only divides the space allotted to the row.
pub struct Container<VM> {
    sizing: element::Sizing,
    group: Group<VM>,
}

pub struct Group<VM> {
    pub direction: Direction,
    pub main: Align,
    pub cross: Align,
    pub padding: Space,
    pub gap: Space,
    pub children: Vec<element::Element<VM>>,
}

impl<VM> Container<VM> {
    size_setters!();

    #[doc(hidden)]
    pub fn row(children: Vec<element::Element<VM>>) -> Self {
        Self::new(Direction::Row, children)
    }

    #[doc(hidden)]
    pub fn column(children: Vec<element::Element<VM>>) -> Self {
        Self::new(Direction::Column, children)
    }

    fn new(direction: Direction, children: Vec<element::Element<VM>>) -> Self {
        Self {
            sizing: element::Sizing::default(),
            group: Group {
                direction,
                main: Align::Start,
                cross: Align::Start,
                padding: Space::Points(0.0),
                gap: Space::Points(0.0),
                children,
            },
        }
    }

    /// Inset the children uniformly on all four sides. Tokens follow the current theme.
    /// Literal values are logical points; negative or nonfinite values mean zero.
    /// Padding does not enlarge a fixed or filled outer box.
    pub fn padding(mut self, padding: impl Into<Space>) -> Self {
        self.group.padding = padding.into();
        self
    }

    /// Set the distance between adjacent children, not before the first or after the last.
    /// Tokens follow the current theme. Literal values are logical points; negative or
    /// nonfinite values mean zero.
    pub fn gap(mut self, gap: impl Into<Space>) -> Self {
        self.group.gap = gap.into();
        self
    }

    /// Position the children as a group on the container's main axis.
    pub fn align_main(mut self, align: Align) -> Self {
        self.group.main = align;
        self
    }

    /// Position natural and fixed-size children on the cross axis; a cross-axis fill stretches.
    pub fn align_cross(mut self, align: Align) -> Self {
        self.group.cross = align;
        self
    }
}

impl<VM> From<Container<VM>> for element::Element<VM> {
    fn from(container: Container<VM>) -> Self {
        Self::group(container.sizing, container.group)
    }
}

/// Declares a horizontal group, preserving the children's order.
#[macro_export]
macro_rules! row {
    ($($child:expr),* $(,)?) => {
        $crate::Container::row(::std::vec![$(::core::convert::Into::into($child)),*])
    };
}

/// Declares a vertical group, preserving the children's order.
#[macro_export]
macro_rules! column {
    ($($child:expr),* $(,)?) => {
        $crate::Container::column(::std::vec![$(::core::convert::Into::into($child)),*])
    };
}
