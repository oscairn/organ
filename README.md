# organ-ernie

A tonewheel organ engine written from scratch in Rust, and a CLAP instrument
plugin (`org.oscairn.organ`) that plays it. The first slice: the generator, the
key click, harmonic percussion and the vibrato/chorus scanner. The rotary
speaker is **not** in this slice; the output stage is where it goes.

The engine costs **3.7–4.2 µs per 64-frame block** at 48 kHz with 10 keys held
and all drawbars out (see [Benchmark](#benchmark)), against setBfree's 400–690
µs for one organ sound.

## What is done

- **Tonewheel generator.** 91 wheels (`src/wheels.rs`) with the standard
  drawbar multipliers (16', 5 1/3', 8', 4', 2 2/3', 2', 1 3/5', 1 1/3', 1').
  Each key is nine wheel taps, not a voice: a key is held or not, and all 61
  keys sound at once with no stealing. Foldback at the top and bottom of the
  wheel range wraps a drawbar that asks past the range by octaves.
- **Key click.** A short noise burst on each key-on.
- **Percussion.** Second or third harmonic, fast or slow decay, soft or normal
  level, single- or multi-trigger.
- **Vibrato/chorus.** V1–V3 and C1–C3 (plus off) as a pitch modulation of
  every tap; the chorus modes add a stereo amplitude spread.
- **Parameters.** All sound-relevant settings are CLAP parameters: nine
  drawbars (0–8 steps), percussion enable, harmonic, decay, level and trigger,
  vibrato mode, and volume.
- **State.** A versioned, fixed-size, little-endian byte format (`ORG1`,
  version 1, one `u32` per parameter), saved and loaded through `clap.state`.
- **Real-time safe.** `process` does no allocation, no locks and no file
  access; the wavetable and per-tap phase increments are filled in `activate`.
- **CLAP plugin.** `cdylib` exporting `clap_entry`, with the params, state,
  audio-ports, note-ports, tail and render extensions. Stereo output, CLAP and
  MIDI note input.

## What is not done

- **Rotary speaker.** No Doppler, no horn/drum, no acceleration. `Engine::render`
  writes the dry mix to both channels; a rotary would sit between the engine
  and the CLAP output buffers in `src/clap.rs` (`plugin_process`).
- The wheel frequencies are the A440 equal-tempered ladder (MIDI 24..=114).
  The historical generator's gear ratios are a published approximation of the
  same notes; the exact integer tooth counts and fractions are not reproduced
  here. Drawbar multipliers that are not octaves (5 1/3', 2 2/3', 1 3/5',
  1 1/3') therefore tap the nearest wheel rather than a pure ratio.
- No `oscairn.*` extensions (UI hints, memory, voice budget), no GUI, no
  preset discovery.
- No oversampling, no aliasing rejection beyond the wavetable's size.

## Build

No network. The only dependency is `clap-sys` 0.5.0, already in the local
Cargo registry; build with `--offline`.

```sh
cargo build --offline
cargo build --release --offline
```

The cdylib is `target/debug/liborgan_ernie.dylib` (macOS) or
`target/release/liborgan_ernie.dylib`.

## Test

```sh
cargo test --offline
```

14 unit tests: the wheel table is the chromatic ladder, foldback wraps into
the wheel range, every key and drawbar taps a wheel in range, octave drawbars
are exact, silence with no keys, a held key produces signal, percussion
single/multi trigger, percussion harmonic selection, all 61 keys sound without
stealing, a drawbar at zero is silent, foldback at both ends still sounds, and
the state round trip plus its rejection of bad magic/version.

## Benchmark

```sh
cargo test --release --offline -- --nocapture bench_64_block
```

Renders 64-frame blocks at 48 kHz with 10 keys held and all drawbars out,
after a warm-up, and prints microseconds per block:

```text
bench_64_block: 3.79 us/block (2000 blocks, 10 keys, 9 drawbars)
```

Measured on the development Mac (Apple Silicon, Rust 1.95, release profile
with LTO): **3.7–4.2 µs per block** across runs. setBfree's figure for one
organ sound is 400–690 µs per block, about three quarters of it in its rotary;
this slice is roughly two orders of magnitude below that, with no rotary.