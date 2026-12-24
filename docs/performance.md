# Organ engine performance: design note (oscairn/organ#1)

The goal of oscairn/organ#1 is an organ that costs less than setBfree on the
FANTOM-07's Cortex-A53 (in-order, dual issue, four cores at 1.8 GHz on the
unit with the performance governor). This note records what the
`opt-study` branch measured and recommends the design to keep.

## Result

`Engine::render`, 128-frame blocks at 48 kHz, all drawbars out, no rotary,
µs per block. A53 = the benchmark binary run on the FANTOM-07, pinned to core
2, with the Oscairn host running beside it. Full table per step in the
README.

| | 10 keys | 61 keys | playing | idle | worst block (61 events) |
| --- | --- | --- | --- | --- | --- |
| `main`, Mac | 10.4 | 23.2 | 16.8 | 5.7 | |
| `main`, A53 | 263 | 637 | 497 | 73.7 | |
| `perf-1`, A53 | 213 | 625 | 484 | 0.11 | |
| `opt-study`, Mac | 1.53 | 2.19 | 2.83 | 0.011 | 8.5 |
| `opt-study`, A53 | 12.3 | 16.8 | 35 | 0.11 | 114-138 |

setBfree on the unit, Leslie off: 205 µs per block (worker CPU, measured
earlier). Our `main` was 300 µs of worker CPU and 263 µs of `render` in this
run, so roughly 40 µs of a block is outside the engine (CLAP wrapper, worker,
IPC). Estimate for `opt-study` in the worker: **about 50-55 µs per block
held, 75 µs while playing hard**, a quarter of setBfree without its Leslie.
That estimate assumes the ~40 µs outside the engine stays the same; it was
not measured with this build.

## Recommended design

1. **One gain per wheel, not taps per key.** Two gain vectors over the
   wheels (`gain_held`, `gain_rel`, 96 floats each, 91 wheels padded to six
   groups of sixteen). A note event moves the key's nine tap gains (drawbar
   level x key taper x wheel level, with the percussion's 1' take-over)
   between the held and releasing sums in place; a drawbar or take-over
   change rebuilds both. A reference count per wheel puts a wheel back to
   exactly 0.0 when no key taps it, so float residue never builds up.
   Each sample is then `sum over wheels of wheel * gain`: the cost does not
   depend on the number of keys (10 and 61 keys: 12.3 and 16.8 µs on the A53,
   the difference is wheel groups that stand still with fewer keys).
2. **Releases as one decaying vector.** All releases share one time
   constant, so the releasing sum decays as one vector:
   `gain_rel *= coef^n` per segment, and the wheel pass ramps linearly from
   its level at the segment start to its level at the end. Segments are at
   most 128 samples; the chord of an exponential with a 1440-sample time
   constant over 128 samples is within 0.1% of it. Per key only the release
   level is kept, to find the sample it reaches 1e-6 and report NOTE_END.
3. **Magic circle wheels.** `c -= e*s; s += e*c` with `e = 2 sin(w/2)`:
   two multiplies and two adds per wheel and sample, no table, no gather, a
   pure sinusoid in exact arithmetic. Float rounding moves the frequency by
   1e-4 cents and lets the amplitude wander (1e-4 after 20 minutes without
   correction); one Newton step per block pulls every wheel back onto its
   invariant `s^2 + c^2 - e s c = 1 - e^2/4` (error below 1e-7). Compared in
   `tests/osc_study.rs`: table + interpolation 8.7 µs, polynomial sine 4.5 µs,
   magic circle 2.0 µs for 96 wheels and one block on the Mac; the circle is
   the only one without a per-sample load or a long polynomial.
4. **Explicit four-lane SIMD, sixteen wheels per pass, four samples per loop
   trip** (`src/simd.rs`: NEON on aarch64, SSE on x86_64, arrays elsewhere;
   mul/add/sub only, so every platform computes the same values). The
   compiler did not vectorise the plain-array loops of step 2 in the engine
   (checked in the Mac build's assembly; a standalone kernel vectorised fully
   only with `target-cpu=cortex-a53`). Sixteen wheels are four independent
   recursions, enough to cover the NEON latency (six cycles in llvm-mca's
   A53 model) without spilling; the fixed four-sample
   trip lets the compiler interleave one sample's mix with the next sample's
   recursion, which the in-order core cannot do itself. llvm-mca with the
   Cortex-A53 model: 56 -> 32 cycles per sample per sixteen wheels, i.e. two
   cycles per wheel and sample. By that model the wheel pass is about 80% of
   a held block on the A53 (6 groups x 128 x 32 cycles = 13.7 µs at 1.8 GHz,
   of the measured 16.8).
5. **Groups no key taps stand still.** A sixteen-wheel group whose gains are
   all zero is skipped (its wheels keep their phase, as the old engine's
   unused wheels did). The worst case, every group, is the 61-key case.
6. **Percussion in lanes, key click as one noise stream.** Percussion keeps
   its own oscillator per key (it restarts at phase 0 on its trigger), as a
   magic circle, sixteen keys per pass. All key clicks are white noise with
   the same decay, so their sum is one noise stream whose power is the sum
   of the clicks' powers: a new click adds 1 to the power. One stream costs
   the same for one click or forty; per-key click noise was the largest cost
   while playing (A53 playing bench: 49 -> 40 µs from this change alone).
7. **The scanner once on the summed signal**, as on the real organ and as the
   engine already did: one swept delay line, not one per wheel.
8. **Sample-accurate events stay.** Events split the block into segments;
   the cost is a wheel pass set-up per segment (about 1.8 µs on the A53), so
   the synthetic worst block, 61 note events at 61 offsets, is 114-138 µs.
   Notes at the same offset share a segment.

## Note events on the A53

`cargo run --release --example bench` plays the B-3 model with every drawbar
out, percussion and chorus C3, 128-frame blocks at 48 kHz. The worst block is
the one where twenty keys change over two held low keys, forty note events at
forty offsets. FANTOM-07, the Oscairn host running beside it, µs per block:

| | idle | 10 keys held, worst | 20+2 keys, mean | 20+2 keys, worst |
| --- | --- | --- | --- | --- |
| before (0.2.6) | 0.3 | 24.5-24.6 | 45-49 | 320-348 |
| after | 0.3 | 24.3-24.4 | 42-44 | 152-153 |

What a note event no longer does:

- Striking a key that is still held rebuilt every key's gains. The key is in
  the held sum already, so only percussion that starts on it now rebuilds.
- Every event kept the transistor generator's gain sums, also while the
  tonewheel generator played. They are kept only while it renders, and a
  generator change rebuilds both generators' sums. Before, a change inside a
  block played the rest of that block with stale release levels.
- Each segment cleared a full 128-sample scratch buffer; it now clears only
  its own samples.

Against 0.2.6 the same notes differ by at most -103 dB below the peak (float
rounding: the sums are rebuilt less often), except the rest of a block after
a generator change inside it, as above. Testing for silent wheel groups in
lanes instead of one gain at a time was tried and dropped: a block of 61 note
events gained 3%, but the held chord lost 10% on the A53.

## What changes in the sound, and why it is inaudible

Measured with `src/bin/refdump.rs` (a 1.5 M-frame sequence with all
drawbars, percussion, vibrato, chorus, releases and foldback keys) and
`src/bin/refcmp.rs` against `perf-1`:

- **Same starting phases: -66 to -72 dB.** The first chord of the sequence
  differs by at most 1.8e-4 (peak 0.507, -69 dB); a fresh ten-key chord from
  `src/bin/scene.rs` by 9.9e-5 to 2.0e-4 (-72 to -66 dB). That is the
  wheels' 1e-4-cent frequency rounding adding up over seconds, a phase
  drift, not a level or spectrum change.
- **Wheel phases after earlier notes.** Untapped wheels now stop sixteen at a
  time instead of one at a time, so after earlier notes the wheels sit at
  other phases. The only place a wheel's phase is audible is against the
  percussion's own oscillator on the same frequency (the 4' or 2 2/3' wheel
  of the key): 32768-sample windows differ in level by up to 0.9 dB there.
  The old engine differs from itself by -2.1 to +0.6 dB in the same window
  when the chord before is released 64 to 448 samples later; the phase was
  never fixed.
- **Key click noise.** A different noise sequence with the same power.
  Several clicks together were a sum of independent uniform noises and are
  now one uniform noise of the same power (same level and spectrum). A key's
  key-off click now adds to what is left of its key-on click instead of
  replacing it, a difference only when a key is released within about 50 ms
  of being pressed. Third-octave bands that hold only click noise differ by
  a few dB between any two noise sequences.
- **Release shape.** A straight line per segment of at most 128 samples
  instead of the exponential (within 0.1% of it), and a key's release ends
  at the end of the segment in which it falls below 1e-6 (-120 dB), not on
  the exact sample. NOTE_END is reported at that segment's last sample.
- **Percussion and click end per segment** below 1e-6 (-120 dB) instead of
  on the exact sample; the 1' drawbar returns at the next segment.

## Answers to the study questions

1. **Polyphony-independent mixing**: yes, and it is the change that matters
   for 61 keys (A53 625 -> 17-20 µs). Alone, with the old table oscillator,
   it is not enough (Mac 6.3 µs for any number of keys, against 6.8 for 10
   keys before): the oscillators become the cost.
2. **Cheap wheel oscillators**: the magic circle wins (above). The recursive
   direct form (`s[n+1] = 2 cos w s[n] - s[n-1]`) was not used: in f32 its
   coefficient near 2 puts the lowest wheel up to 0.2% (3 cents) off. A
   smaller table only reduces the error budget (256 entries: 7.5e-5), not
   the cost; the gather is the cost.
3. **Layout**: structure of arrays, fixed groups of sixteen wheels, a
   compile-time `RAMP` variant so the held-only pass has no ramp adds, the
   leakage term compiled out while `LEAKAGE` is zero, no branch in the inner
   loop. A compacted active-wheel list was not needed: skipping whole groups
   gets most of the saving without moving oscillator state, and the budget
   is set by the worst case anyway.
4. **Precision and rate**: envelopes per segment (above). Rendering the two
   lowest groups (wheels up to about 250 Hz) at a quarter rate would save at
   most a quarter of the wheel pass, about 3 µs on the A53, less an
   interpolator on their sum; not worth the code and the interpolation error
   now. The scanner costs about 3 µs on the A53 while vibrato or chorus is on
   (playing bench with and without C3).
5. **Further cuts, not done**:
   - *Percussion from the wheel* is done on `opt-fixes` (the owner's choice:
     the source is a per-sound parameter, from the wheel by default). The
     percussion level is summed per wheel into the wheel pass, so it is in
     phase with the wheel and costs no oscillator pass; the separate
     oscillator is still there for a sound that asks for it. The Mac playing
     bench went from 2.75 to 2.04 µs per block with the wheel source.
   - *Fused multiply-add* on aarch64: llvm-mca gives 32.5 -> 27.6 cycles per
     sample per sixteen wheels (-15%, about 2 µs), at the price of different
     values on aarch64 and x86_64.
   - *Event grid*: applying note events on an 8- or 16-sample grid (0.17 or
     0.33 ms) would cap a block at 16 or 8 segments and the worst block at
     about 45 or 30 µs on the A53.

## Found on the way

- Percussion was not scaled by the key's release: after note-off it kept
  sounding at its own level until the key's release ended (about 0.4 s), then
  stopped at once. Both `perf-1` and `opt-study` did this; `opt-fixes` fixes
  it (the percussion level is multiplied by the key's release).
- The old benchmark's "61 keys" pressed MIDI 60-120; only 37 are on the
  manual.

## Measure on the unit

1. Worker CPU per block in the real host with this build (10 keys, all
   drawbars, no rotary, 128 frames), against setBfree's 205 µs, to confirm
   the ~40 µs outside the engine.
2. The worst block (max, not mean) while playing fast with multi-trigger
   percussion and chorus, and with a chord whose notes arrive at many
   different sample offsets.
3. Engine cost with the host idle (here the host was running on the same
   cores, so the numbers above may be a little high).
4. A listening check of percussion, key click and chorus against `perf-1`.
