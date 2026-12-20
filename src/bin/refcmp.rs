//! Compare two `refdump` renders (oscairn/organ#1): the sample difference in
//! the steady chord, and per 32768-sample window the level and spectrum
//! difference. `cargo run --release --bin refcmp -- old.bin new.bin`
use std::f64::consts::PI;

/// 32768 samples (1.5 Hz bins) resolve every pair of wheels, so a band's
/// energy does not depend on the phase between two wheels in it.
const WIN: usize = 32768;

fn load(path: &str) -> Vec<f32> {
    let b = std::fs::read(path).expect("read");
    // Left channel only; right is the same signal.
    b.as_chunks::<8>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

/// Hann-windowed magnitude spectrum in dB, WIN/2 bins (radix-2 FFT).
fn spectrum(x: &[f32]) -> Vec<f64> {
    let mut re: Vec<f64> = (0..WIN)
        .map(|i| x[i] as f64 * (0.5 - 0.5 * (2.0 * PI * i as f64 / WIN as f64).cos()))
        .collect();
    let mut im = vec![0.0f64; WIN];
    let bits = WIN.trailing_zeros();
    for i in 0..WIN {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if j > i {
            re.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= WIN {
        let ang = -2.0 * PI / len as f64;
        for start in (0..WIN).step_by(len) {
            for k in 0..len / 2 {
                let (wr, wi) = ((ang * k as f64).cos(), (ang * k as f64).sin());
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len *= 2;
    }
    (0..WIN / 2)
        .map(|k| 10.0 * (re[k] * re[k] + im[k] * im[k] + 1e-30).log10())
        .collect()
}

/// Energy per third-octave band (dB) from a dB spectrum.
fn bands(spec: &[f64]) -> Vec<f64> {
    let hz = 48000.0 / WIN as f64;
    let mut out = Vec::new();
    let mut lo = 50.0f64;
    while lo < 20000.0 {
        let hi = lo * 2f64.powf(1.0 / 3.0);
        let e: f64 = (0..spec.len())
            .filter(|&k| (k as f64 * hz) >= lo && (k as f64 * hz) < hi)
            .map(|k| 10f64.powf(spec[k] / 10.0))
            .sum();
        out.push(10.0 * (e + 1e-30).log10());
        lo = hi;
    }
    out
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| v as f64 * v as f64).sum::<f64>() / x.len() as f64).sqrt()
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (old, new) = (load(&a[1]), load(&a[2]));
    assert_eq!(old.len(), new.len());
    // The steady ten-key chord: blocks 600..2100 of 64 (after the clicks).
    let (s0, s1) = (600 * 64, 2100 * 64);
    let d = old[s0..s1]
        .iter()
        .zip(&new[s0..s1])
        .map(|(x, y)| (x - y).abs())
        .fold(0.0f32, f32::max);
    let peak = old[s0..s1].iter().map(|x| x.abs()).fold(0.0f32, f32::max);
    println!(
        "steady chord: max sample difference {d:.2e} (peak {peak:.3}, {:.0} dB below it)",
        20.0 * (d / peak).log10()
    );
    let (mut worst_level, mut worst_spec, mut windows) = (0.0f64, 0.0f64, 0);
    for w in 0..old.len() / WIN {
        let (x, y) = (&old[w * WIN..(w + 1) * WIN], &new[w * WIN..(w + 1) * WIN]);
        let (rx, ry) = (rms(x), rms(y));
        if rx < 1e-5 && ry < 1e-5 {
            continue;
        }
        windows += 1;
        let level = 20.0 * (ry / rx).log10();
        let (sx, sy) = (spectrum(x), spectrum(y));
        // Third-octave bands from 50 Hz: single bins of the click noise vary
        // by tens of dB between two noise sequences, bands do not.
        let (bx, by) = (bands(&sx), bands(&sy));
        let top = bx.iter().cloned().fold(f64::MIN, f64::max);
        // Bands within 40 dB of the window's loudest.
        let spec = bx
            .iter()
            .zip(&by)
            .filter(|(p, _)| **p > top - 40.0)
            .map(|(p, q)| (p - q).abs())
            .fold(0.0, f64::max);
        if level.abs() > 0.25 || spec > 1.0 {
            println!(
                "window {w} (sample {}): level {level:+.3} dB, third-octave bands {spec:.2} dB",
                w * WIN
            );
        }
        if std::env::var("REFCMP_BANDS").is_ok_and(|v| v == w.to_string()) {
            for (i, (p, q)) in bx.iter().zip(&by).enumerate() {
                println!(
                    "  band {i} ({:.0} Hz): {p:.1} vs {q:.1} dB",
                    50.0 * 2f64.powf(i as f64 / 3.0)
                );
            }
        }
        worst_level = worst_level.max(level.abs());
        worst_spec = worst_spec.max(spec);
    }
    println!("{windows} sounding windows: worst level difference {worst_level:.3} dB, worst third-octave band difference {worst_spec:.2} dB (bands within 40 dB of the loudest)");
}
