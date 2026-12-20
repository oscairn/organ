//! Wheel oscillator study (oscairn/organ#1): error and cost of five ways to
//! make 92 sine wheels (91 + one pad) for a 128-frame block, summed with a
//! per-wheel gain, the inner loop of the organ.
//!
//! Run with `cargo test --release --test osc_study -- --nocapture`.

use oscairn_organ::wheels::{wheel_freq, WHEEL_COUNT};
use std::f64::consts::PI;

const NW: usize = 96;
const N: usize = 128;
const SR: f64 = 48000.0;

fn incs() -> [u32; NW] {
    let mut inc = [0u32; NW];
    for (w, x) in inc[..WHEEL_COUNT].iter_mut().enumerate() {
        *x = ((wheel_freq(w) / SR) * 4294967296.0) as u32;
    }
    inc
}

fn table(bits: u32) -> Vec<f32> {
    let n = 1usize << bits;
    (0..=n)
        .map(|i| (2.0 * PI * i as f64 / n as f64).sin() as f32)
        .collect()
}

/// The reference: the exact sine of the 32-bit phase accumulator.
fn exact(inc: u32, n: u64) -> f64 {
    let p = (inc as u64).wrapping_mul(n + 1) & 0xFFFF_FFFF;
    (2.0 * PI * p as f64 / 4294967296.0).sin()
}

trait Osc {
    fn block(&mut self, gain: &[f32; NW], out: &mut [f32; N]);
    /// Wheel `w`'s next sample alone (for the error test).
    fn one(&mut self, w: usize) -> f32;
}

struct Table {
    t: Vec<f32>,
    shift: u32,
    phase: [u32; NW],
    inc: [u32; NW],
    quad: bool,
}

impl Table {
    fn new(bits: u32, quad: bool) -> Self {
        Table {
            t: table(bits),
            shift: 32 - bits,
            phase: [0; NW],
            inc: incs(),
            quad,
        }
    }
    #[inline(always)]
    fn val(&self, p: u32) -> f32 {
        let ti = (p >> self.shift) as usize;
        let fr = ((p << (32 - self.shift)) >> 16) as f32 * (1.0 / 65536.0);
        let v = self.t[ti] + fr * (self.t[ti + 1] - self.t[ti]);
        if self.quad {
            // The current engine's leakage read (LEAKAGE is all zero).
            v + 0.0 * self.t[(p.wrapping_add(0x4000_0000) >> self.shift) as usize]
        } else {
            v
        }
    }
}

impl Osc for Table {
    fn block(&mut self, gain: &[f32; NW], out: &mut [f32; N]) {
        for o in out.iter_mut() {
            let mut acc = 0.0;
            #[allow(clippy::needless_range_loop)]
            // the body calls self.val, which borrows all of self
            for w in 0..NW {
                self.phase[w] = self.phase[w].wrapping_add(self.inc[w]);
                acc += self.val(self.phase[w]) * gain[w];
            }
            *o = acc;
        }
    }
    fn one(&mut self, w: usize) -> f32 {
        self.phase[w] = self.phase[w].wrapping_add(self.inc[w]);
        self.val(self.phase[w])
    }
}

/// Magic circle: c -= e*s; s += e*c, e = 2 sin(w/2). Two multiplies per
/// sample, a pure sine in exact arithmetic; float rounding makes the amplitude
/// wander slowly, so `renorm` pulls it back once per block.
struct Circle {
    s: [f32; NW],
    c: [f32; NW],
    e: [f32; NW],
    renorm: bool,
}

impl Circle {
    fn new(renorm: bool) -> Self {
        let inc = incs();
        let mut o = Circle {
            s: [0.0; NW],
            c: [0.0; NW],
            e: [0.0; NW],
            renorm,
        };
        for (w, &inc_w) in inc.iter().enumerate() {
            let om = 2.0 * PI * inc_w as f64 / 4294967296.0;
            let e = 2.0 * (om / 2.0).sin();
            o.e[w] = e as f32;
            // s0 = sin 0 = 0, s1 = sin om: c0 = (s1 - s0) / e + e * s0.
            o.c[w] = if e > 0.0 { (om.sin() / e) as f32 } else { 0.0 };
        }
        o
    }
    /// Scale (s, c) back onto the invariant s^2 + c^2 - e s c = c0^2.
    fn renorm(&mut self) {
        for w in 0..NW {
            let (s, c, e) = (self.s[w], self.c[w], self.e[w]);
            let want = 1.0 - e * e / 4.0; // c0^2 for unit amplitude
            let have = s * s + c * c - e * s * c;
            // One Newton step of 1/sqrt, enough for a drift of 1e-5.
            let k = 1.5 - 0.5 * have / want.max(1e-30);
            self.s[w] = s * k;
            self.c[w] = c * k;
        }
    }
}

impl Osc for Circle {
    fn block(&mut self, gain: &[f32; NW], out: &mut [f32; N]) {
        // Four groups of four wheels at once: the recursion is a chain of four
        // dependent operations per sample, so independent groups fill the
        // pipeline (an in-order core cannot do this reordering itself).
        const G: usize = 4;
        let mut acc = [[0.0f32; 4]; N];
        for b in 0..NW / (4 * G) {
            let mut s = [[0.0f32; 4]; G];
            let mut c = [[0.0f32; 4]; G];
            let mut e = [[0.0f32; 4]; G];
            let mut k = [[0.0f32; 4]; G];
            for g in 0..G {
                for l in 0..4 {
                    let w = (b * G + g) * 4 + l;
                    s[g][l] = self.s[w];
                    c[g][l] = self.c[w];
                    e[g][l] = self.e[w];
                    k[g][l] = gain[w];
                }
            }
            for a in acc.iter_mut() {
                for g in 0..G {
                    for l in 0..4 {
                        c[g][l] -= e[g][l] * s[g][l];
                        s[g][l] += e[g][l] * c[g][l];
                    }
                }
                for l in 0..4 {
                    a[l] += (k[0][l] * s[0][l] + k[1][l] * s[1][l])
                        + (k[2][l] * s[2][l] + k[3][l] * s[3][l]);
                }
            }
            for g in 0..G {
                for l in 0..4 {
                    let w = (b * G + g) * 4 + l;
                    self.s[w] = s[g][l];
                    self.c[w] = c[g][l];
                }
            }
        }
        for (o, a) in out.iter_mut().zip(acc.iter()) {
            *o = (a[0] + a[1]) + (a[2] + a[3]);
        }
        if self.renorm {
            self.renorm();
        }
    }
    fn one(&mut self, w: usize) -> f32 {
        self.c[w] -= self.e[w] * self.s[w];
        self.s[w] += self.e[w] * self.c[w];
        self.s[w]
    }
}

/// The circle's two errors: the worst amplitude error after `secs` (per-block
/// stepping, so renormalisation runs as in the engine) and the worst frequency
/// error from rounding `e` to f32, in cents.
fn circle_error(renorm: bool, secs: f64) -> (f64, f64) {
    let mut o = Circle::new(renorm);
    let gain = [0.0f32; NW];
    let mut out = [0.0f32; N];
    for _ in 0..(secs * SR) as usize / N {
        o.block(&gain, &mut out);
    }
    let inc = incs();
    let (mut amp, mut cents) = (0.0f64, 0.0f64);
    for (w, &inc_w) in inc[..WHEEL_COUNT].iter().enumerate() {
        let (s, c, e) = (o.s[w] as f64, o.c[w] as f64, o.e[w] as f64);
        let a = ((s * s + c * c - e * s * c) / (1.0 - e * e / 4.0)).sqrt();
        amp = amp.max((a - 1.0).abs());
        let om = 2.0 * PI * inc_w as f64 / 4294967296.0;
        let om_f32 = 2.0 * (e / 2.0).asin();
        cents = cents.max((1200.0 * (om_f32 / om).log2()).abs());
    }
    (amp, cents)
}

/// Phase accumulator and an odd 7th-order polynomial for sin, branch-free.
struct Poly {
    phase: [u32; NW],
    inc: [u32; NW],
}

#[inline(always)]
// The study's minimax coefficients: 3.141_592 is the fit, not pi, so it stays.
#[allow(clippy::approx_constant)]
fn poly_sin(p: u32) -> f32 {
    // x in [-1, 1) is the phase in half turns; fold to [-1/2, 1/2] and use
    // sin(pi x) with sin(pi (1 - x)) = sin(pi x).
    let x = (p as i32) as f32 * (1.0 / 2147483648.0);
    let ax = x.abs();
    let y = (0.5 - (ax - 0.5).abs()).copysign(x);
    let y2 = y * y;
    // Minimax-style coefficients for sin(pi y), |y| <= 1/2.
    y * (3.141_592 + y2 * (-5.167_708 + y2 * (2.549_761_4 + y2 * -0.586_666_4)))
}

impl Osc for Poly {
    fn block(&mut self, gain: &[f32; NW], out: &mut [f32; N]) {
        let mut acc = [[0.0f32; 4]; N];
        for g in 0..NW / 4 {
            let mut p = [0u32; 4];
            let mut inc = [0u32; 4];
            let mut k = [0.0f32; 4];
            for l in 0..4 {
                p[l] = self.phase[g * 4 + l];
                inc[l] = self.inc[g * 4 + l];
                k[l] = gain[g * 4 + l];
            }
            for a in acc.iter_mut() {
                for l in 0..4 {
                    p[l] = p[l].wrapping_add(inc[l]);
                    a[l] += k[l] * poly_sin(p[l]);
                }
            }
            for (l, &pl) in p.iter().enumerate() {
                self.phase[g * 4 + l] = pl;
            }
        }
        for (o, a) in out.iter_mut().zip(acc.iter()) {
            *o = (a[0] + a[1]) + (a[2] + a[3]);
        }
    }
    fn one(&mut self, w: usize) -> f32 {
        self.phase[w] = self.phase[w].wrapping_add(self.inc[w]);
        poly_sin(self.phase[w])
    }
}

fn cost(o: &mut dyn Osc) -> f64 {
    let gain = [0.1f32; NW];
    let mut out = [0.0f32; N];
    let mut best = f64::MAX;
    for _ in 0..5 {
        let t = std::time::Instant::now();
        for _ in 0..4000 {
            o.block(&gain, &mut out);
            std::hint::black_box(&out);
        }
        best = best.min(t.elapsed().as_secs_f64() * 1e6 / 4000.0);
    }
    best
}

/// Worst error against the exact accumulator sine over `secs`, all wheels.
/// `blockwise` steps the oscillator a block at a time (so `Circle`
/// renormalises as it would in the engine).
fn error(mk: &dyn Fn() -> Box<dyn Osc>, secs: f64, blockwise: bool) -> f64 {
    let inc = incs();
    let n = (secs * SR) as u64 / N as u64 * N as u64;
    let mut worst = 0.0f64;
    for w in 0..WHEEL_COUNT {
        let mut o = mk();
        let mut gain = [0.0f32; NW];
        gain[w] = 1.0;
        let mut out = [0.0f32; N];
        let mut i = 0u64;
        while i < n {
            if blockwise {
                o.block(&gain, &mut out);
                for (s, &x) in out.iter().enumerate() {
                    worst = worst.max((x as f64 - exact(inc[w], i + s as u64)).abs());
                }
                i += N as u64;
            } else {
                worst = worst.max((o.one(w) as f64 - exact(inc[w], i)).abs());
                i += 1;
            }
        }
    }
    worst
}

#[test]
// The study's table of variants is clearer written out than as a type alias.
#[allow(clippy::type_complexity)]
fn osc_study() {
    let kinds: [(&str, &dyn Fn() -> Box<dyn Osc>); 4] = [
        ("table 2048 + interp + quad read (today)", &|| {
            Box::new(Table::new(11, true))
        }),
        ("table 2048 + interp", &|| Box::new(Table::new(11, false))),
        ("table 256 + interp", &|| Box::new(Table::new(8, false))),
        ("phase + 7th-order polynomial", &|| {
            Box::new(Poly {
                phase: [0; NW],
                inc: incs(),
            })
        }),
    ];
    // OSC_LONG=<seconds> runs the circle's drift test longer.
    let long = std::env::var("OSC_LONG")
        .map(|v| v.parse().unwrap())
        .unwrap_or(10.0);
    for (name, mk) in kinds {
        let us = cost(&mut *mk());
        let err = error(mk, 10.0, true);
        println!(
            "osc {name}: {us:.3} us per 128-frame block (96 wheels), max error {err:.2e} ({:.0} dB) over 10 s",
            20.0 * err.log10()
        );
    }
    for renorm in [false, true] {
        let us = cost(&mut Circle::new(renorm));
        let (amp, cents) = circle_error(renorm, long);
        println!(
            "osc magic circle, renorm {renorm}: {us:.3} us per 128-frame block (96 wheels), amplitude error {amp:.2e} after {long} s, frequency error {cents:.1e} cents"
        );
    }
}
