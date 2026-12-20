//! Four f32 lanes for the wheel and percussion passes (oscairn/organ#1).
//!
//! The compiler does not vectorise those loops on its own (it did for some
//! target CPUs and not others), so the lanes are explicit: NEON on aarch64,
//! SSE on x86_64, a plain array elsewhere. Only mul, add and sub, no fused
//! multiply-add, so every platform computes the same values.

use std::ops::{Add, Mul, Sub};

#[cfg(target_arch = "aarch64")]
use std::arch::aarch64::*;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::*;

#[derive(Clone, Copy)]
pub struct F4(
    #[cfg(target_arch = "aarch64")] float32x4_t,
    #[cfg(target_arch = "x86_64")] __m128,
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))] [f32; 4],
);

// NEON and SSE2 are part of the base aarch64 and x86_64 targets, so these
// intrinsics are always available; the pointer loads are on in-bounds arrays.
#[allow(unused_unsafe)]
impl F4 {
    #[inline(always)]
    pub fn load(a: &[f32; 4]) -> F4 {
        #[cfg(target_arch = "aarch64")]
        return F4(unsafe { vld1q_f32(a.as_ptr()) });
        #[cfg(target_arch = "x86_64")]
        return F4(unsafe { _mm_loadu_ps(a.as_ptr()) });
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        return F4(*a);
    }
    #[inline(always)]
    pub fn store(self, a: &mut [f32; 4]) {
        #[cfg(target_arch = "aarch64")]
        unsafe {
            vst1q_f32(a.as_mut_ptr(), self.0)
        };
        #[cfg(target_arch = "x86_64")]
        unsafe {
            _mm_storeu_ps(a.as_mut_ptr(), self.0)
        };
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        {
            *a = self.0;
        }
    }
    #[inline(always)]
    pub fn splat(v: f32) -> F4 {
        F4::load(&[v; 4])
    }
    #[inline(always)]
    pub fn to_array(self) -> [f32; 4] {
        let mut a = [0.0; 4];
        self.store(&mut a);
        a
    }
}

macro_rules! op {
    ($tr:ident, $f:ident, $neon:ident, $sse:ident, $op:tt) => {
        impl $tr for F4 {
            type Output = F4;
            #[inline(always)]
            #[allow(unused_unsafe)]
            fn $f(self, o: F4) -> F4 {
                #[cfg(target_arch = "aarch64")]
                return F4(unsafe { $neon(self.0, o.0) });
                #[cfg(target_arch = "x86_64")]
                return F4(unsafe { $sse(self.0, o.0) });
                #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
                return F4([self.0[0] $op o.0[0], self.0[1] $op o.0[1], self.0[2] $op o.0[2], self.0[3] $op o.0[3]]);
            }
        }
    };
}
op!(Add, add, vaddq_f32, _mm_add_ps, +);
op!(Sub, sub, vsubq_f32, _mm_sub_ps, -);
op!(Mul, mul, vmulq_f32, _mm_mul_ps, *);

#[cfg(test)]
mod tests {
    use super::F4;

    #[test]
    fn lanes_compute_like_scalars() {
        let (a, b) = ([1.5f32, -2.0, 3.25, 0.0], [0.5f32, 4.0, -1.0, 7.0]);
        let (x, y) = (F4::load(&a), F4::load(&b));
        for l in 0..4 {
            assert_eq!((x + y).to_array()[l], a[l] + b[l]);
            assert_eq!((x - y).to_array()[l], a[l] - b[l]);
            assert_eq!((x * y).to_array()[l], a[l] * b[l]);
        }
        assert_eq!(F4::splat(2.0).to_array(), [2.0; 4]);
    }
}
