macro_rules! flags {
    ($name:ident: $bits:ty { $($(#[$doc:meta])* $flag:ident = $value:expr),* $(,)? }) => {
        #[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
        pub struct $name($bits);

        impl $name {
            pub const NONE: Self = Self(0);
            $($(#[$doc])* pub const $flag: Self = Self($value);)*

            pub const fn bits(self) -> $bits {
                self.0
            }
            pub const fn is_empty(self) -> bool {
                self.0 == 0
            }
            pub const fn contains(self, other: Self) -> bool {
                self.0 & other.0 == other.0
            }
            pub const fn intersects(self, other: Self) -> bool {
                self.0 & other.0 != 0
            }
            pub const fn with(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }
            pub const fn without(self, other: Self) -> Self {
                Self(self.0 & !other.0)
            }
        }
        impl std::ops::BitOr for $name {
            type Output = Self;
            fn bitor(self, other: Self) -> Self {
                self.with(other)
            }
        }
        impl std::ops::BitOrAssign for $name {
            fn bitor_assign(&mut self, other: Self) {
                *self = self.with(other)
            }
        }
        impl std::fmt::Debug for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                let mut names = f.debug_set();
                $(if !Self::$flag.is_empty() && self.contains(Self::$flag) {
                    names.entry(&format_args!("{}", stringify!($flag)));
                })*
                names.finish()
            }
        }
    };
}
