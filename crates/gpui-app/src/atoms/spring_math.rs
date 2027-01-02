#![allow(unused_imports)]
//! 1:1 port of CirrusMusic `ui/theme/spring_math.h` (MIT).
//! Upstream: https://github.com/soramanew/CirrusMusic @ 207ddd179c736279f8e2101e4f4278b6de22701b
//! Rewrite: header-only C++ -> Rust; the analytic equations and branch
//! boundaries (z<1, z==1, z>1) and settle threshold default 0.001 are kept.
pub use crate::atoms::cirrus::{
    spring_advance, spring_settle_seconds, RetargetSpring, SpringState,
};
