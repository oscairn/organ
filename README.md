# Oscairn Organ

A tonewheel organ engine written from scratch in Rust, and a CLAP instrument
plugin (`org.oscairn.organ`) that plays it. This is the second slice: the
generator, the key click, harmonic percussion and the vibrato/chorus scanner
are in place; the note release, the sample-accurate event path and the state
and parameter plumbing are in place; the rotary speaker is **not** part of
this plugin (it is a separate effect, `org.oscairn.rotary`, in the
[oscairn/effects](https://github.com/oscairn/effects) repository).

On the FANTOM-07's Cortex-A53 the engine costs **12 µs per 128-frame block**
at 48 kHz with 10 keys held and all drawbars out, **17 µs with all 61 keys
held** (1.5 and 2.2 µs on the development Mac); see [Benchmark](#benchmark)
and [docs/performance.md](docs/performance.md).

Every parameter is documented in [docs/parameters.md](docs/parameters.md) and every
voicing-model field in [docs/models.md](docs/models.md); `tests/docs.rs` fails
when either drifts from the code.

## What is done

- **Tonewheel generator.** Not an equal-tempered table. The generator is a
  20 rev/s motor, twelve driving/driven gear pairs and ninety-one toothed
  wheels (2..192 teeth); a wheel's frequency is
  `teeth * 20 * driver / driven`, which is slightly off equal temperament.
  The twelve pairs are the published Hammond ratios (C 85/104, C# 71/82,
  D 67/73, D# 35/36, E 69/67, F 12/11, F# 37/32, G 49/40, G# 48/37, A 11/8,
  A# 67/46, B 54/35) and the wheels are C1..F#8 with 2, 4, 8, 16, 32, 64 and
  128 teeth for C1-B7 and 192 for C8-F#8, as the B-3's are (setBfree
  `src/tonegen.c:144-157,1449-1463`). There is **one oscillator per wheel**,
  so keys that tap the same wheel stay coherent; a key is nine taps into the
  shared wheels, not nine oscillators. The drawbar-to-wheel map is the B-3
  wheel-index offsets (16' = -12, 5 1/3' = +7, 8' = 0, 4' = +12,
  2 2/3' = +19, 2' = +24, 1 3/5' = +28, 1 1/3' = +31, 1' = +36). A tap above
  the top wheel folds back down by whole octaves, as the B-3's top footages
  do; the 16' of C2-D#2 reads the real wheels C1-D#1 (the B-3's wheels
  1-4).
- **Keys outside the manual.** The manual is C2-C7; every other MIDI note
  plays too, by the voicing's `out_of_range` setting. **Extend** (the
  default) goes on past the generator's ends with extra wheels built like
  the real ones (an octave of the nearest real wheel of the same pitch class,
  with its voicing), so each key sounds its own pitch and its drawbars fold
  as the manual's do. **Fold** plays the nearest octave of the manual, as a
  B-3 folds its footages back. The manual's own keys render bit for bit the
  same in both (`tests/range_fingerprint.rs`). The transistor generator
  always folds: its footage bank holds the manual's pitches only.
- **Key click.** A short noise burst on each key-on and each key-off, at the
  Key Click level (0 = off, 0-10, default 3) times the share of the drawbars
  that are out. The default is a judgment call (no measured B3 click level
  was found): about 20 dB under the tone's peak at 888000000. The sampled
  clicks of a voicing follow the same level.
- **Percussion.** Second (4' wheel) or third (2 2/3' wheel) harmonic, fast or
  slow decay, soft or normal level, single- or multi-trigger. While the
  percussion is on, the 1' drawbar is silent on every key, as on a B3; the
  percussion follows the key's release. A
  sound picks the source: the wheel (in phase with it, the default) or a
  separate oscillator restarting at phase 0.
- **Vibrato/chorus.** A delay line swept at the scanner rate (6.9 Hz) through
  the B-3 line box's taps for V1-V3 (0.36, 0.54 and 0.80 ms deep), C1-C3 = the
  vibrato signal mixed with the dry signal.
- **Note release.** A short release instead of a hard gate, a key-off click,
  and a cutoff that stops every envelope at silence (no denormal tail).
- **Events.** Note and parameter events are applied at their sample offset, not
  at the start of the block.
- **Parameters.** All sound-relevant settings are CLAP parameters: nine
  drawbars (0-8 steps), percussion enable, harmonic, decay, level, trigger and
  source, vibrato mode, volume, key click, generator type and voicing, and
  the rest in [docs/parameters.md](docs/parameters.md).
  `text_to_value` parses the same text `value_to_text` writes.
- **Voicing models.** Library items (`<Name>.ovoicing/voicing.json`, type
  `org.oscairn.organ.voicing`), chosen through the host's item picker
  (`oscairn.item-choice/draft-1`) and swapped into the engine while keys sound.
  The built-in Oscairn model is in the code; setBfree is in `Voicings/`; the
  Hammond, Korg, Roland and Nord voicings are kept under `Models/` and published as
  separate packages; see [docs/models.md](docs/models.md).
- **State.** A versioned, little-endian byte format (`ORG1`, version 9, one
  `u32` per parameter and the voicing model's id and hash), saved and loaded through
  `clap.state`; older versions load as [docs/parameters.md](docs/parameters.md)
  describes.
  A version 1 state (no percussion source), version 2 state (no Key Click) or
  version 3 state (no generator type or voicing) loads with what it lacks at
  its default. Every value is clamped on load. Parameter ids never move: the
  percussion source, added later, is id 16, Key Click id 17, the generator
  type id 18 and the transistor generator's voicing id 19.
- **Real-time safe.** `process` does no allocation, no locks and no file
  access (a voicing model is read and prepared on the main thread); the
  scanner's wavetable and the tap table are filled in `activate`, and the
  wheel and percussion oscillators are magic-circle oscillators, the wheels
  renormalised once per block.
- **CLAP plugin.** `cdylib` exporting `clap_entry`, with the params, state,
  audio-ports, note-ports, tail, render and `oscairn.item-choice/draft-1`
  extensions, parameter flush output
  and `NOTE_END`. Stereo output, CLAP and MIDI note input.

## What is real, what is TODO, and why

The architecture is real; the historical numbers behind it are not all in.

- **Real:** the generator model (motor, gear pairs, tooth counts, per-wheel
  phase, drawbar wheel-index offsets, octave foldback), the shared
  wheel phase, the percussion wheel taps and 1' take-over, the swept-delay
  scanner, the release and key-off click, the sample-offset event path, the
  parameter and state plumbing.
- **Real:** the twelve gear pairs (`GEAR_TEETH`) and the ninety-one wheel
  tooth counts (`WHEEL_TEETH`) are the published Hammond ratios (setBfree
  `src/tonegen.c:144-157`) and the B-3's tooth counts (2, 4, 8, 16, 32, 64
  and 128 for C1-B7, 192 for C8-F#8; setBfree `src/tonegen.c:1451-1455`), at
  the generator's 20 rev/s shaft speed (`src/tonegen.c:1463`). The twelve
  ratios are a semitone apart, so no two adjacent keys are closer than 90
  cents; the A wheel is exact at 20 rev/s (440.0 Hz), the other pitch classes
  are a few cents off equal temperament (worst wheel 2.0 cents).
- **TODO(historical):** the foldback is by whole octaves into the top
  wheels, not checked against the B-3's exact table.
- **TODO(historical):** percussion decay times (0.9 s fast, 3.0 s slow) and
  soft/normal levels (0.3/0.6) are placeholders, not service-manual values.
- **Real:** the V1-V3 sweep depths: the line box's 44.7 us per section
  (500 mH, 0.004 uF) and the sections the scanner's terminals tap, from Werner,
  Dunkel and Germain, "A Computational Model of the Hammond Organ
  Vibrato/Chorus using Wave Digital Filters", DAFx-16, 2016, Tables 1 and 2.
- **TODO(historical):** the scanner rate (6.9 Hz) and the C1-C3 mixes are
  placeholders. The line box's level loss and lowpass along the line are not
  modelled.
- **TODO(historical):** `src/voicing.rs` holds the per-wheel level, the
  per-wheel leakage and the per-key taper as data tables, uniform in the
  built-in model; the shipped B-3 and C-3 files set a key taper, the
  Korg CX-3 files set a wheel level, a key taper and a drawbar law, the
  Roland VTW file sets a wheel level and a drawbar law, the Nord C2D and
  Organ 3 files set a wheel level, a key taper, a drawbar law, the wheel cycles
  and the lowest wheel, and the file format also carries `drawbar_law`,
  `foldback_db_per_octave` and `lowest_wheel`
  (docs/models.md). They are the replaceable voicing model.
- **Not done:** the rotary speaker is a separate effect, `org.oscairn.rotary`,
  in the [oscairn/effects](https://github.com/oscairn/effects) repository, not
  part of this plugin; no `oscairn.*` extensions but `oscairn.assets`'
  `library_root` for the voicing models (no UI hints, memory, voice budget),
  no GUI, no preset discovery; no oversampling (the wheels are pure sines,
  the highest at 5.9 kHz); the B-3's complex-tone wheels 1-12 (oscairn/organ#2)
  have no sourced waveform, so the wheel waveforms stay uniform.

## Build

No network. The dependencies are `clap-sys` 0.5.0 and `serde_json` (the
voicing model reader), already in the local Cargo registry; build with
`--offline`.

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

27 tests: the SIMD lanes, the wheel frequency formula and tooth range, the wheels are not
an equal-tempered ladder, the drawbar offsets, the foldback table at both ends,
the percussion wheel taps, the rendered frequency of a held key, two keys on
one wheel staying coherent, the percussion take-over and trigger modes, the
percussion decay, the release, the key-off click, the scanner rate and depth,
the chorus mix, the sample-offset event path, the silence cutoff, all 61 keys
without stealing, a zero drawbar, foldback at both ends, the state round trip
the state clamp, a key pressed again during its release (every key still
ends), and the CLAP layer (the instance is its `clap_plugin`; NOTE_END
carries the note-on's id, port and channel).

## Benchmark

```sh
cargo test --release --offline --test bench -- --nocapture
```

Renders blocks at 48 kHz with all drawbars out, after a half-second warm-up,
and prints the best of five runs of 4000 blocks in microseconds per block.
128-frame blocks are what the FANTOM worker uses. `10 keys` is MIDI 60-69,
`61 keys` the whole manual (36-96); `playing` changes a ten-key chord every
128 ms with multi-trigger percussion and chorus C3, so key clicks, releases
and percussion always sound; `idle` has no key.

```text
bench 10 keys, 64: 0.779 us/block
bench 61 keys, 64: 1.087 us/block
bench 10 keys, 128: 1.530 us/block
bench 61 keys, 128: 2.192 us/block
bench playing, 128: 2.825 us/block
bench idle, 128: 0.011 us/block
```

`tests/evbench.rs` times the worst single block: 61 note events at 61
different sample offsets, so 61 segments (`bench event storm: 8.5 us` on the
Mac, 114-138 µs on the A53).

Measured on the development Mac (Apple M5 Ultra, Rust 1.95, release profile
with LTO). The same test binary, built for `aarch64-unknown-linux-gnu`
(static, in the `oscairn-ci-rust` container) and run on the FANTOM-07
(Cortex-A53 at 1.8 GHz, pinned to core 2 with `taskset`, the Oscairn host
running beside it), is the A53 column below. What the benchmark does **not**
include: the rotary speaker, the CLAP wrapper's event and flush work, and the
worker's own overhead; it measures `Engine::render` only.

The old benchmark's "61 keys" pressed MIDI 60-120, of which only 37 keys are
on the manual; the numbers below use the real 61.

### Performance work, step by step (oscairn/organ#1)

128-frame blocks, µs per block. "Mac" is the development Mac, "A53" the
FANTOM-07. For comparison, setBfree's engine measured earlier on the same
unit (128 frames, 10 keys, all drawbars), Leslie off: 205 µs (with Leslie
361 µs); our `main` measured the same way was 300 µs of worker CPU.

| step | 10 keys Mac | 61 keys Mac | playing Mac | idle Mac | 10 keys A53 | 61 keys A53 | playing A53 | idle A53 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `main` (per-key taps, every wheel and key every sample) | 10.41 | 23.25 | 16.77 | 5.69 | 263 | 637 | 497 | 73.7 |
| `perf-1` (sleep when silent, visit only sounding keys and tapped wheels) | 6.82 | 21.49 | 15.05 | 0.011 | 213 | 625 | 484 | 0.107 |
| 1. one gain per wheel, today's table oscillator, all wheels (not committed) | 6.33 | 6.33 | 12.82 | | | | | |
| 2. one gain per wheel, magic circle oscillators, 16 wheels per pass | 2.10 | 2.11 | 7.73 | 0.010 | 19.7 | 20.1 | 125 | 0.108 |
| 3. explicit NEON/SSE lanes, four samples per loop trip, percussion in lanes, one click noise stream, untapped wheel groups stand still | 1.54 | 2.22 | 2.92 | 0.011 | 12.2 | 17.0 | 37.7 | 0.109 |
| 4. note events update the gain sums in place; the releasing keys' sum decays as one vector | 1.53 | 2.19 | 2.83 | 0.011 | 12.3 | 16.8 | 35.2 | 0.115 |
| 5. the fixes of `opt-fixes`: percussion follows the release and comes from the wheel by default | 1.49 | 2.14 | 2.04 | 0.012 | not measured | not measured | not measured | not measured |

Step 1 shows that the per-wheel gain alone makes the cost independent of the
number of keys but leaves the table oscillator as the bottleneck. Step 2 is
the oscillator change. Step 3 is mostly for the A53: the compiler did not
vectorise step 2's loops (checked in the Mac build's assembly), and an
in-order core needs the four-sample unroll to overlap one sample's mix with
the next sample's recursion (llvm-mca with the Cortex-A53 model: 56 -> 32
cycles per sample for sixteen wheels).
Per-key click noise was the largest cost while playing; the clicks now share
one stream (see the design note). Step 4 makes a segment's cost independent
of the number of releasing keys; the event storm block is 11.0 -> 8.5 µs on
the Mac and unchanged on the A53 (112 µs before, 114-138 µs after, with the
host running beside it), where the per-segment wheel pass set-up dominates.

The wheel oscillator study is `tests/osc_study.rs`
(`cargo test --release --test osc_study -- --nocapture`): cost and error of
five oscillators for 96 wheels and one 128-frame block on the Mac.

| oscillator | µs per block | error |
| --- | --- | --- |
| table 2048 + linear interpolation + quadrature read (the old engine) | 11.7 | 1.2e-6 |
| table 2048 + linear interpolation | 8.66 | 1.2e-6 |
| table 256 + linear interpolation | 8.60 | 7.5e-5 |
| phase accumulator + 7th-order polynomial, 4 lanes | 4.55 | 7.1e-5 |
| magic circle, 16 lanes, renormalised per block | 2.01 | amplitude 9e-8 after 20 min, frequency 1e-4 cents |

### Earlier: the `perf-1` steps

Recorded on `perf-1` with the old benchmark (64-frame blocks, 2000 blocks,
"61 keys" = 37 keys on the manual):

Each step was measured with that benchmark on the same machine, and the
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

### Sound

`src/bin/refdump.rs` renders a fixed 1.5 M-frame sequence (all drawbars,
percussion, chorus and vibrato, releases, foldback keys) and
`src/bin/refcmp.rs` compares two renders. Against `perf-1`:

- Where both engines start from the same wheel phases (the first chord, and
  fresh-engine chords from `src/bin/scene.rs`), the largest sample difference
  is 1.8e-4 (-69 dB below the peak); for a fresh ten-key chord 9.9e-5 to
  2.0e-4 (-72 to -66 dB). That is the wheels' frequency rounding (1e-4
  cents) adding up over seconds.
- Elsewhere the wheel phases differ (untapped groups of sixteen wheels stop
  together, not wheel by wheel), so the phase between a key's percussion and
  its own 4' wheel differs: window levels differ by up to 0.9 dB. The old
  engine differs from itself by -2.1 to +0.6 dB in the same window when the
  chord before is released 64 to 448 samples later.
- The key click noise is a different noise sequence with the same power, so
  third-octave bands with only click noise in them differ by a few dB.

## License

GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`); see
[LICENSE](LICENSE). `clap-sys` is MIT or Apache-2.0.
