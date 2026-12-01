// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use taffy::TraversePartialTree;
use taffy::prelude::TaffyMaxContent;

use super::container;
use super::element;
use crate::Space;
use crate::Spacing;

/// Logical coordinates relative to the content view's top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Frame {
    /// Report whether `[x, y]` (in logical points) falls within the half-open rectangle
    /// `[x, x + width) × [y, y + height)`.
    pub fn contains(&self, [x, y]: [f32; 2]) -> bool {
        x >= self.x && x < self.x + self.width && y >= self.y && y < self.y + self.height
    }
}

/// The outer size of one control, as `[width, height]` in logical points.
#[derive(Clone, Copy, Default)]
pub struct LeafMeasurement {
    /// The control's natural size.
    pub preferred: [f32; 2],
    /// The smallest usable allocation on a fill axis.
    pub usable: [f32; 2],
}

/// Leaves carry their current intrinsic size, in the same order as the mounted controls.
pub struct Layout {
    tree: taffy::TaffyTree<Declaration>,
    root: taffy::NodeId,
    leaves: Vec<taffy::NodeId>,
    spacing: Spacing,
    themed_groups: Vec<taffy::NodeId>,
}

// Only real declarations have context. A group's content node may be its inset child.
struct Declaration {
    sizing: element::Sizing,
    kind: LayoutKind,
}

enum LayoutKind {
    Leaf([f32; 2]),
    Group { direction: container::Direction, padding: Space, gap: Space, content: taffy::NodeId },
}

struct MountBuilder<VM> {
    tree: taffy::TaffyTree<Declaration>,
    leaves: Vec<taffy::NodeId>,
    controls: Vec<element::Control<VM>>,
    themed_groups: Vec<taffy::NodeId>,
    spacing: Spacing,
}

impl<VM> MountBuilder<VM> {
    fn new() -> Self {
        let mut tree = taffy::TaffyTree::new();
        // Frames are logical points. The host alone knows the current backing scale.
        tree.disable_rounding();
        Self {
            tree,
            leaves: Vec::new(),
            controls: Vec::new(),
            themed_groups: Vec::new(),
            spacing: crate::Theme::default().spacing,
        }
    }

    fn mount_node(&mut self, item: element::Element<VM>, parent: Option<container::Direction>) -> taffy::NodeId {
        let (sizing, node) = item.into_parts();
        match node {
            element::Node::Control(control) => {
                let style = Layout::node_style(sizing, parent, false);
                let leaf = self
                    .tree
                    .new_leaf_with_context(style, Declaration { sizing, kind: LayoutKind::Leaf([0.; 2]) })
                    .expect("new leaf insertion into layout tree cannot fail");
                self.leaves.push(leaf);
                self.controls.push(control);
                leaf
            }
            element::Node::Group(group) => {
                let children: Vec<_> =
                    group.children.into_iter().map(|child| self.mount_node(child, Some(group.direction))).collect();
                let box_style = Layout::node_style(sizing, parent, true);
                let padding = group.padding.resolve(&self.spacing);
                // CSS floors a flex item's basis and minimum size at its padding. Keep the
                // outer size independent: a padded group can still get exactly zero points, or
                // the same outer share as an unpadded sibling. One inset content node suffices.
                // Themed padding always creates an inset content node so apply_spacing can update
                // its margin later without rebuilding the tree.
                let inset = !matches!(group.padding, Space::Points(_)) || padding > 0.0;
                let (mut style, outer) = if inset {
                    (
                        taffy::Style {
                            margin: taffy::Rect::length(padding),
                            min_size: taffy::Size::zero(),
                            flex_grow: 1.0,
                            ..Default::default()
                        },
                        Some(box_style),
                    )
                } else {
                    (box_style, None)
                };
                style.flex_direction = match group.direction {
                    container::Direction::Row => taffy::FlexDirection::Row,
                    container::Direction::Column => taffy::FlexDirection::Column,
                };
                style.justify_content = match group.main {
                    container::Align::Start => taffy::JustifyContent::START,
                    container::Align::Center => taffy::JustifyContent::SAFE_CENTER,
                    container::Align::End => taffy::JustifyContent::SAFE_END,
                };
                style.align_items = match group.cross {
                    container::Align::Start => taffy::AlignItems::START,
                    container::Align::Center => taffy::AlignItems::SAFE_CENTER,
                    container::Align::End => taffy::AlignItems::SAFE_END,
                };
                style.gap = taffy::Size::length(group.gap.resolve(&self.spacing));
                let content =
                    self.tree.new_with_children(style, &children).expect("all child nodes belong to this layout tree");
                let node = match outer {
                    Some(style) => self
                        .tree
                        .new_with_children(style, &[content])
                        .expect("content node belongs to this layout tree"),
                    None => content,
                };
                let kind =
                    LayoutKind::Group { direction: group.direction, padding: group.padding, gap: group.gap, content };
                self.tree
                    .set_node_context(node, Some(Declaration { sizing, kind }))
                    .expect("newly created group node belongs to this layout tree");
                if !matches!((group.padding, group.gap), (Space::Points(_), Space::Points(_))) {
                    self.themed_groups.push(node);
                }
                node
            }
        }
    }
}

impl Layout {
    /// Build layout and collect controls in one pass. Both use declaration order.
    pub fn mount<VM>(item: element::Element<VM>) -> (Self, Vec<element::Control<VM>>) {
        let mut builder = MountBuilder::new();
        let root = builder.mount_node(item, None);
        (
            Self {
                tree: builder.tree,
                root,
                leaves: builder.leaves,
                spacing: builder.spacing,
                themed_groups: builder.themed_groups,
            },
            builder.controls,
        )
    }

    fn node_style(sizing: element::Sizing, parent: Option<container::Direction>, is_group: bool) -> taffy::Style {
        let dimension = |size| match size {
            element::Size::Points(points) => {
                taffy::Dimension::length(if points.is_finite() { points.max(0.) } else { 0. })
            }
            element::Size::Natural if is_group && parent.is_none() => taffy::Dimension::percent(1.0),
            element::Size::Fill if parent.is_none() => taffy::Dimension::percent(1.0),
            element::Size::Natural | element::Size::Fill => taffy::Dimension::auto(),
        };
        let mut style = taffy::Style {
            size: taffy::Size { width: dimension(sizing.width), height: dimension(sizing.height) },
            min_size: taffy::Size::zero(),
            flex_shrink: 0.0,
            ..Default::default()
        };
        let (main, cross) = match parent {
            Some(container::Direction::Row) => (sizing.width, sizing.height),
            Some(container::Direction::Column) => (sizing.height, sizing.width),
            None => return style,
        };
        if main == element::Size::Fill {
            style.flex_grow = 1.0;
            // Zero when dividing a known space, intrinsic when measuring a natural parent.
            style.flex_basis = taffy::Dimension::percent(0.0);
        }
        if cross == element::Size::Fill {
            style.align_self = Some(taffy::AlignSelf::STRETCH);
        }
        style
    }

    fn apply_spacing(&mut self, spacing: &Spacing) {
        if self.spacing == *spacing {
            return;
        }
        for &node in &self.themed_groups {
            let Some(Declaration { kind: LayoutKind::Group { content, padding, gap, .. }, .. }) =
                self.tree.get_node_context(node)
            else {
                unreachable!("only groups have themed spacing");
            };
            let content = *content;
            let inset = padding.resolve(spacing);
            let separation = gap.resolve(spacing);
            if inset != padding.resolve(&self.spacing) || separation != gap.resolve(&self.spacing) {
                // Themed padding always has a dedicated inset content node (created in mount_node).
                let current = self.tree.style(content).expect("content node belongs to this layout tree");
                let style = taffy::Style {
                    margin: taffy::Rect::length(inset),
                    gap: taffy::Size::length(separation),
                    ..current.clone()
                };
                self.tree.set_style(content, style).expect("content node belongs to this layout tree");
            }
        }
        self.spacing = *spacing;
    }

    /// Return the minimum `[width, height]` in logical points without assigning a viewport.
    /// `measurements` must contain one entry per leaf in declaration order.
    /// Main-axis fills reserve equal outer shares; nested natural axes use their measured intrinsic extents.
    pub fn minimum(&mut self, measurements: &[LeafMeasurement], spacing: &Spacing) -> [f32; 2] {
        assert_eq!(measurements.len(), self.leaves.len(), "one measurement is required per control");
        self.apply_spacing(spacing);
        self.measure(taffy::Size::MAX_CONTENT, measurements);
        let mut next_leaf = 0;
        let (_, result) = self.measure_min(self.root, measurements, &mut next_leaf);
        debug_assert_eq!(next_leaf, self.leaves.len());
        result.map(|extent| extent.ceil().min(f32::MAX as f64) as f32)
    }

    fn measure_min(
        &self,
        node: taffy::NodeId,
        measurements: &[LeafMeasurement],
        leaf_index: &mut usize,
    ) -> (&element::Sizing, [f64; 2]) {
        let Declaration { sizing, kind } =
            self.tree.get_node_context(node).expect("measure_min only visits declared nodes");
        let axes = [sizing.width, sizing.height];
        let mut size = [0.; 2];
        match kind {
            LayoutKind::Leaf(preferred) => {
                let index = *leaf_index;
                *leaf_index += 1;
                for (axis, extent) in axes.into_iter().enumerate() {
                    size[axis] = f64::from(match extent {
                        element::Size::Fill => measurements[index].usable[axis],
                        element::Size::Natural => preferred[axis],
                        element::Size::Points(points) => {
                            if points.is_finite() {
                                points.max(0.)
                            } else {
                                0.
                            }
                        }
                    });
                }
            }
            LayoutKind::Group { direction, padding, gap, content } => {
                let main = match direction {
                    container::Direction::Row => 0,
                    container::Direction::Column => 1,
                };
                let cross = 1 - main;
                let mut count = 0;
                let mut fills = 0;
                let mut largest_fill = 0_f64;
                for child in self.tree.child_ids(*content) {
                    let (child_sizing, child_size) = self.measure_min(child, measurements, leaf_index);
                    if [child_sizing.width, child_sizing.height][main] == element::Size::Fill {
                        fills += 1;
                        largest_fill = largest_fill.max(child_size[main]);
                    } else {
                        size[main] += child_size[main];
                    }
                    size[cross] = size[cross].max(child_size[cross]);
                    count += 1;
                }
                size[main] += f64::from(fills) * largest_fill;
                if count > 1 {
                    size[main] += f64::from(count - 1) * f64::from(gap.resolve(&self.spacing));
                }
                let inset = 2. * f64::from(padding.resolve(&self.spacing));
                // Unlike nested groups, natural root axes reserve the minima of their children;
                // nested natural axes use Taffy's max-content intrinsic extents.
                let intrinsic = if node != self.root && axes.contains(&element::Size::Natural) {
                    let actual = self.tree.layout(node).expect("layout was computed for all tree nodes").size;
                    Some([f64::from(actual.width), f64::from(actual.height)])
                } else {
                    None
                };
                for (axis, extent) in axes.into_iter().enumerate() {
                    size[axis] = match (extent, intrinsic) {
                        (element::Size::Fill, _) | (element::Size::Natural, None) => size[axis] + inset,
                        (element::Size::Natural, Some(actual)) => actual[axis],
                        // Fixed outer boxes hold even when the contents cannot fit.
                        (element::Size::Points(points), _) => {
                            f64::from(if points.is_finite() { points.max(0.) } else { 0. })
                        }
                    };
                }
            }
        }
        (sizing, size)
    }

    /// Compute one [`Frame`] per leaf in declaration order for the `[width, height]` viewport in
    /// logical points. Panics if `measurements.len()` does not equal the mounted leaf count.
    pub fn frames(
        &mut self,
        [width, height]: [f32; 2],
        measurements: &[LeafMeasurement],
        spacing: &Spacing,
    ) -> Vec<Frame> {
        assert_eq!(measurements.len(), self.leaves.len(), "one measurement is required per control");
        self.apply_spacing(spacing);
        self.measure(
            taffy::Size {
                width: taffy::AvailableSpace::Definite(width),
                height: taffy::AvailableSpace::Definite(height),
            },
            measurements,
        );
        let mut frames = Vec::with_capacity(self.leaves.len());
        self.collect_frames(self.root, [0.0; 2], &mut frames);
        frames
    }

    fn measure(&mut self, available: taffy::Size<taffy::AvailableSpace>, measurements: &[LeafMeasurement]) {
        for (&leaf, measurement) in self.leaves.iter().zip(measurements) {
            let Some(Declaration { kind: LayoutKind::Leaf(measured), .. }) = self.tree.get_node_context_mut(leaf)
            else {
                unreachable!("only leaves have intrinsic sizes")
            };
            if *measured != measurement.preferred {
                *measured = measurement.preferred;
                self.tree.mark_dirty(leaf).expect("leaf node belongs to this layout tree");
            }
        }
        self.tree
            .compute_layout_with_measure(self.root, available, |inputs, _, context, style| {
                taffy::compute_leaf_layout(
                    inputs,
                    style,
                    |_, _| 0.0,
                    |known, _| {
                        let [width, height] = match context {
                            Some(Declaration { kind: LayoutKind::Leaf(intrinsic), .. }) => *intrinsic,
                            _ => [0.; 2],
                        };
                        known.unwrap_or(taffy::Size { width, height })
                    },
                )
            })
            .expect("root node belongs to this layout tree");
    }

    fn collect_frames(&self, node: taffy::NodeId, parent: [f32; 2], frames: &mut Vec<Frame>) {
        let layout = self.tree.layout(node).expect("layout was computed for all tree nodes");
        let x = parent[0] + layout.location.x;
        let y = parent[1] + layout.location.y;
        if matches!(self.tree.get_node_context(node), Some(Declaration { kind: LayoutKind::Leaf(_), .. })) {
            frames.push(Frame { x, y, width: layout.size.width, height: layout.size.height });
        } else {
            for child in self.tree.child_ids(node) {
                self.collect_frames(child, [x, y], frames);
            }
        }
    }
}

#[cfg(test)]
#[path = "layout_test.rs"]
mod tests;
