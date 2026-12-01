// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

/// A form leaf, or one of the independently addressable faces of a radio group.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Target {
    /// 0-based declaration index of the leaf in the mounted form.
    pub id: usize,
    /// 0-based option index within a radio group, or `None` for single-face leaves.
    pub option: Option<usize>,
}

impl Target {
    pub fn leaf(id: usize) -> Self {
        Self { id, option: None }
    }

    pub fn radio(id: usize, option: usize) -> Self {
        Self { id, option: Some(option) }
    }
}
