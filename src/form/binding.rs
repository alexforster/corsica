// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

/// The value a binding accepts, and the representation its getter returns.
/// Text borrows from the ViewModel; scalar values and optional choice keys can read by value.
pub trait BindingValue: 'static {
    /// The result of reading this value for the lifetime of the ViewModel borrow.
    type Read<'a>;

    /// Read a field in the representation expected by its control.
    fn read(&self) -> Self::Read<'_>;
}

impl BindingValue for String {
    type Read<'a> = &'a str;

    fn read(&self) -> &str {
        self.as_str()
    }
}

macro_rules! impl_copied_binding_value {
    ($($ty:ty),+ $(,)?) => {
        $(
            impl BindingValue for $ty {
                type Read<'a> = Self;

                fn read(&self) -> Self {
                    *self
                }
            }
        )+
    };
}

impl_copied_binding_value!(bool, char, i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, f32, f64, ());

impl<K: Clone + 'static> BindingValue for Option<K> {
    type Read<'a> = Self;

    fn read(&self) -> Self {
        self.clone()
    }
}

enum Getter<VM, T: BindingValue> {
    Direct(for<'a> fn(&'a VM) -> T::Read<'a>),
    Borrowed(fn(&VM) -> &T),
}

/// A getter for the authoritative value and a setter for a requested replacement.
/// The setter may normalize or reject a request; presentation rereads the getter.
pub struct Binding<VM, T: BindingValue = String> {
    get: Getter<VM, T>,
    set: fn(&mut VM, T),
}

impl<VM> Binding<VM> {
    /// Read borrowed text and take ownership of each committed replacement.
    pub fn accessors(get: fn(&VM) -> &str, set: fn(&mut VM, String)) -> Self {
        Self::from_field(get, set)
    }
}

impl<VM, T: Copy + for<'a> BindingValue<Read<'a> = T>> Binding<VM, T> {
    /// Bind a copyable value through methods that read and write it by value.
    pub fn copied(get: fn(&VM) -> T, set: fn(&mut VM, T)) -> Self {
        Self::from_field(get, set)
    }
}

impl<VM, T: Clone + for<'a> BindingValue<Read<'a> = T>> Binding<VM, T> {
    /// Bind a cloneable value, such as an optional choice key, through a borrowed getter.
    /// The control can compare the current value without cloning it. The setter takes
    /// ownership of each requested replacement.
    pub fn cloned(get: fn(&VM) -> &T, set: fn(&mut VM, T)) -> Self {
        Self::from_field_ref(get, set)
    }

    pub(super) fn with_value<R>(&self, vm: &VM, read: impl FnOnce(&T) -> R) -> R {
        match self.get {
            Getter::Direct(get) => read(&get(vm)),
            Getter::Borrowed(get) => read(get(vm)),
        }
    }
}

impl<VM, T: BindingValue> Binding<VM, T> {
    fn from_field(get: for<'a> fn(&'a VM) -> T::Read<'a>, set: fn(&mut VM, T)) -> Self {
        Self { get: Getter::Direct(get), set }
    }

    #[doc(hidden)]
    pub fn from_field_ref(get: fn(&VM) -> &T, set: fn(&mut VM, T)) -> Self {
        Self { get: Getter::Borrowed(get), set }
    }

    pub(super) fn read<'a>(&self, vm: &'a VM) -> T::Read<'a> {
        match self.get {
            Getter::Direct(get) => get(vm),
            Getter::Borrowed(get) => get(vm).read(),
        }
    }

    pub(super) fn write(&self, vm: &mut VM, value: T) {
        (self.set)(vm, value);
    }
}

/// Bind a writable field, using [`BindingValue`] to choose how it is read.
#[macro_export]
macro_rules! field {
    ($model:ident :: $field:ident) => {
        $crate::Binding::from_field_ref(|model: &$model| &model.$field, |model, value| model.$field = value)
    };
}
