# Oscairn Organ

A tonewheel organ engine written from scratch in Rust, and a CLAP instrument
plugin (`org.oscairn.organ`) that plays it. This is the second slice: the
generator, the key click, harmonic percussion and the vibrato/chorus scanner
are in place; the note release, the sample-accurate event path and the state
and parameter plumbing are in place; the rotary speaker is **not** (the output
stage is where it goes).

The engine costs **5.4 µs per 64-frame block** at 48 kHz with 10 keys held and
all drawbars out, **8.8 µs with all 61 keys held** (see
[Benchmark](#benchmark)).

## What is done

- **Tonewheel generator.** Not an equal-tempered table. The generator is a
  20 rev/s motor, twelve driving/driven gear pairs and ninety-one toothed
  wheels (2..192 teeth); a wheel's frequency is
  `teeth * 20 * driver / driven`, which is slightly off equal temperament.
  There is **one phase accumulator per wheel**, so keys that tap the same wheel
  stay coherent; a key is nine taps into the shared wheels, not nine
  oscillators. The drawbar-to-wheel map is the B-3 wheel-index offsets (16' =
  -12, 5 1/3' = +7, 8' = 0, 4' = +12, 2 2/3' = +19, 2' = +24, 1 3/5' = +28,
  1 1/3' = +31, 1' = +36) and a tap past either end of the wheel range folds
  back to the other end in wheel indices.
- **Key click.** A short noise burst on each key-on and each key-off.
- **Percussion.** Second (4' wheel) or third (2 2/3' wheel) harmonic, fast or
  slow decay, soft or normal level, single- or multi-trigger. While it sounds
  it takes over the key's 1' drawbar.
- **Vibrato/chorus.** A delay line swept at the scanner rate (6.9 Hz), V1-V3
  depths, C1-C3 = the vibrato signal mixed with the dry signal.
- **Note release.** A short release instead of a hard gate, a key-off click,
  and a cutoff that stops every envelope at silence (no denormal tail).
- **Events.** Note and parameter events are applied at their sample offset, not
  at the start of the block.
- **Parameters.** All sound-relevant settings are CLAP parameters: nine
  drawbars (0-8 steps), percussion enable, harmonic, decay, level and trigger,
  vibrato mode, and volume. `text_to_value` parses the same text
  `value_to_text` writes.
- **State.** A versioned, fixed-size, little-endian byte format (`ORG1`,
  version 1, one `u32` per parameter), saved and loaded through `clap.state`.
  Every value is clamped on load.
- **Real-time safe.** `process` does no allocation, no locks and no file
  access; the wavetable, the per-wheel phase increments and the tap table are
  filled in `activate`.
- **CLAP plugin.** `cdylib` exporting `clap_entry`, with the params, state,
  audio-ports, note-ports, tail and render extensions, parameter flush output
  and `NOTE_END`. Stereo output, CLAP and MIDI note input.

## What is real, what is TODO, and why

The architecture is real; the historical numbers behind it are not all in.

- **Real:** the generator model (motor, gear pairs, tooth counts, per-wheel
  phase, drawbar wheel-index offsets, foldback in wheel indices), the shared
  wheel phase, the percussion wheel taps and 1' take-over, the swept-delay
  scanner, the release and key-off click, the sample-offset event path, the
  parameter and state plumbing.
- **TODO(historical):** the twelve gear pairs (`GEAR_TEETH`) and the
  ninety-one wheel tooth counts (`WHEEL_TEETH`) are a provisional
  reconstruction, not the service-manual numbers. Each wheel's gear pair and
  tooth count is the best approximation of its nominal equal-tempered pitch
  (MIDI 28..=118) that can be built from the twelve ratios with 2..=192 teeth;
  the twelve ratios are the best rational approximations of the twelve
  equal-tempered semitones with both counts at most 63. The result is slightly
  off equal temperament (worst wheel 51 cents flat, the lowest; every wheel
  from MIDI 36 up is within 2 cents). The motor speed of 20 rev/s is from the
  generator's specification (Hammond tonewheel generator service manual,
  generator/motor section; exact page and edition not verified offline).
- **TODO(historical):** the foldback wheel assignments are the wrap-around
  rule, not the B-3's exact table.
- **TODO(historical):** percussion decay times (0.9 s fast, 3.0 s slow) and
  soft/normal levels (0.3/0.6) are placeholders, not service-manual values.
- **TODO(historical):** the scanner rate (6.9 Hz), the V1-V3 sweep depths and
  the C1-C3 mixes are placeholders.
- **TODO(historical):** `src/voicing.rs` holds the per-wheel level, the
  per-wheel leakage and the per-key taper as data tables, all uniform for now.
  They are the replaceable voicing model.
- **Not done:** the rotary speaker (no Doppler, no horn/drum, no
  acceleration); no `oscairn.*` extensions (UI hints, memory, voice budget),
  no GUI, no preset discovery; no oversampling, no aliasing rejection beyond
  the wavetable's size.

## Build

No network. The only dependency is `clap-sys` 0.5.0, already in the local
Cargo registry; build with `--offline`.

```sh
cargo build --offline
cargo build --release --offline
```

The cdylib is `target/release/liboscairn_organ.dylib` (macOS) or
`target/release/liboscairn_organ.so` (Linux); rename it to `.clap`. The
release package for every Oscairn platform is built by
`.github/workflows/release.yml` (see `tools/release/`).

## Test

```sh
cargo test --offline
```

26 tests: the wheel frequency formula and tooth range, the wheels are not
an equal-tempered ladder, the drawbar offsets, the foldback table at both ends,
the percussion wheel taps, the rendered frequency of a held key, two keys on
one wheel staying coherent, the percussion take-over and trigger modes, the
percussion decay, the release, the key-off click, the scanner rate and depth,
the chorus mix, the sample-offset event path, the silence cutoff, all 61 keys
without stealing, a zero drawbar, foldback at both ends, the state round trip
the state clamp, a key pressed again during its release (no leaked wheel
references), and the CLAP layer (the instance is its `clap_plugin`; NOTE_END
carries the note-on's id, port and channel; keys outside the organ's range
end at once).

## Benchmark

```sh
cargo test --release --offline -- --nocapture bench
```

Renders 64-frame blocks at 48 kHz with all drawbars out, after a warm-up, and
prints microseconds per block:

```text
bench_64_block: 3.41 us/block (2000 blocks, 10 keys, 9 drawbars)
bench_64_block_all_keys: 7.76 us/block (2000 blocks, 61 keys, 9 drawbars)
bench_64_block_idle: 0.0083 us/block (2000 blocks, no keys)
```

Measured on the development Mac (Apple Silicon, Rust 1.95, release profile
with LTO). What the benchmark does **not** include: the rotary speaker,
oversampling, the CLAP wrapper's event and flush work, and any host overhead;
it measures `Engine::render` only, with every drawbar at full and with the
scanner off.

### Performance work, step by step

Each step was measured with the benchmark above on the same machine, and the
rendered output was compared against a reference render made before the first
step (all drawbars out, percussion, chorus, release, foldback keys, 1.5 M
frames): every step is bit-identical to that reference, so the max sample
difference is 0.

| step | 10 keys (µs/block) | 61 keys (µs/block) | idle (µs/block) |
| --- | --- | --- | --- |
| before | 6.08 | 8.81 | not measured |
| 1. sleep when silent | 6.69 | 9.60 | 0.0102 |
| 2. visit only held or releasing keys | 3.42 | 7.96 | 0.0118 |
| 3. branch-free key mix, shared wheel pass | 3.40 | 7.75 | 0.0084 |
| 4. two fixed wheel words | 3.37 | 7.63 | 0.0083 |
| 5. percussion harmonic, tail | 3.41 | 7.76 | 0.0083 |

Step 1 costs about 10% while notes sound (the delay-line occupancy count and
the sounding set) and takes the idle case from a full generator pass to
essentially nothing. Step 2 is the large win: the per-sample loops walk set
bits instead of 61 keys and 91 wheels. Step 3 removes the per-key branch and
the nine-iteration tap loop. Step 4 gives the compiler two fixed bitset words
instead of a slice; the release build emits no SIMD in `render` (no `ldr q`,
no `fadd.4s`), because each wheel's wavetable read is a gather and the set-bit
walk is a dependency chain, so no intrinsics were added.

setBfree's figure for one organ sound is 400-690 µs per block, about three
quarters of it in its rotary; this slice is roughly two orders of magnitude
below that, with no rotary.

## License

GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`); see
[LICENSE](LICENSE). `clap-sys` is MIT or Apache-2.0.
