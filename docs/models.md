# Voicing models

A voicing model is the part of the organ's sound that belongs to an instrument
rather than to the engine: the per-wheel level and leakage, the per-key taper,
the wheel waveforms, the key clicks, the compartment crosstalk, the percussion
and robbing behavior, and the transistor generator's tabs and filter. In the
code it is the `Voicing` struct in `src/voicing.rs`. The engine reads it at
`Engine::activate` (`src/dsp.rs`).

The parameters are in [parameters.md](parameters.md). The rotary speaker is a
separate effect and is not covered here; see
[oscairn/effects](https://github.com/oscairn/effects).

## What exists today, and what does not

Read this first, because it is shorter than the plan the issue describes.

- A model is **compiled Rust**: a `Voicing` value built by a constructor in
  `src/voicing.rs`. Seven exist (table below).
- There is **no model file format** on `main`. No `org.oscairn.organ/voicing`
  asset type, no schema, no reader, no packager entry, and no host or package
  documentation for one. Nothing in the repository loads a voicing from a file.
- The plugin does **not select a model**: `plugin_activate` in `src/clap.rs`
  calls `engine.activate(sample_rate, &Voicing::default())`. The shipped
  constructors other than `default` are used by tests only. No parameter, state
  field or layout control chooses one.
- No parameter default is set by a model. The four parameters that have a
  matching model field are listed in [parameters.md](parameters.md).
- Consequently "old model files without newer fields" do not exist yet. What
  does exist is the old **state** compatibility, below.

The owner's plan (oscairn/organ#2) is a model asset that also sets some
parameter defaults, and old files without a field loading with the field's
default. When that is built this file must be rewritten: the sections on making,
validating, packaging, installing and selecting your own model describe only the
steps that work today (a source change and a rebuild).

## The fields

Every field of `Voicing` and of `ComboVoicing` has a row. `tests/docs.rs` fails
if a field is added to or removed from either struct without a row here, if a
row's type differs from the source, or if a scalar field's default here differs
from `Voicing::default()` or `ComboVoicing::default()`.

"Hidden" means the field is model-only: no CLAP parameter exposes it. A field
marked with a parameter is the model's counterpart of that parameter.
"Read" says whether the engine reads the field on `main`.

Wheels are numbered 1 to 91 (C1 to F#8) and indexed 0 to 90. Keys of the manual
are indexed 0 to 60 (MIDI 36 to 96). Linear gains are plain multipliers.

### `Voicing`

| Field | Type | Default | Read | Parameter | Unit and range | What it changes in the sound |
| --- | --- | --- | --- | --- | --- | --- |
| `Voicing.wheel_level` | `[f32; WHEEL_COUNT]` | 1.0 for every wheel | yes | hidden | linear gain, 91 entries; the code does not limit the range | The output level of each tone wheel. An extra wheel (a key outside the manual under Extend) takes the level of the real wheel it is built from. |
| `Voicing.leakage` | `[f32; WHEEL_COUNT]` | 0.0 for every wheel | yes | hidden | linear amount, 91 entries; the code does not limit the range | The amount of the wheel's own signal, a quarter cycle out of phase (quadrature), that is added to its output. All zeros skips the code path, so the output is unchanged. |
| `Voicing.key_taper` | `[f32; KEY_COUNT]` | 1.0 for every key | yes | hidden | linear gain, 61 entries; the code does not limit the range | One gain applied to the whole set of taps of a key (not per drawbar). A key outside the manual takes the taper of the manual key nearest to it. |
| `Voicing.wave` | `[Wave; WHEEL_COUNT]` | `Wave::Sine` for every wheel | yes | hidden | `Sine`, or `Cycle(Vec<f32>)`: one cycle of samples | The waveform of each wheel. A `Cycle` is band-limited at `activate` for the wheel's frequency (harmonics at or above 0.45 times the sample rate are dropped) into a 256-point table. |
| `Voicing.noise_click` | `f32` | 1.0 | yes | hidden | linear gain; 1.0 is the plugin's own noise click, 0.0 none | Level of the shared noise burst on key-on and key-off, multiplying the click level the Key Click parameter sets. |
| `Voicing.sample_click` | `f32` | 0.0 | yes | hidden | linear gain; 0.0 is no sampled click | Level of the recorded key clicks from `clicks`, on the same Key Click level. |
| `Voicing.clicks` | `Option<&'a dyn ClickBank>` | none | yes | hidden | a bank with one key-on and one key-off clip per MIDI key, any sample rate | The recorded key-on and key-off clips (`ClickBank`; `MemoryClickBank` is the in-memory one). They are resampled to the host rate at `activate`. A key without a clip has no sampled click. At most 16 sampled clicks sound at once; a seventeenth steals the oldest. |
| `Voicing.combo` | `[ComboVoicing; 2]` | `[vox_continental(), farfisa_compact()]` | yes | hidden (the Voicing parameter picks the entry) | two entries | The transistor generator's two voicings. Index 0 is `Vox Continental`, index 1 `Farfisa Compact`. See `ComboVoicing` below. |
| `Voicing.out_of_range` | `OutOfRange` | Extend | at `activate` only | Out of Range (20) | `Extend` or `Fold` | What the tonewheel generator plays for a key outside C2-C7. The Out of Range parameter replaces this on the first render, so on `main` the model's value has no lasting effect. |
| `Voicing.compartment_crosstalk` | `f32` | 0.0 | yes | hidden | fraction of the partner wheel mixed in; 0.01 is -40 dB; 0.0 is off | Each wheel sounds at (1 - level) of its own gain plus level of its compartment partner's gain (`WHEEL_PAIR`, src/wheels.rs). Wheels 37-41 have no partner. |
| `Voicing.perc_cancel_1ft` | `bool` | true | no | Percussion 1' Cancel (22) | true or false | Whether percussion silences the 1' drawbar. Recorded for the shipped models; the engine reads the parameter, not this field. |
| `Voicing.perc_cancel_scope` | `PercCancelScope` | Always | no | hidden | `Always` or `PresetBOnly` | Which keys the cancel applies to: every key, or only the B preset as the XK-5 manual describes it. No engine code uses it. |
| `Voicing.perc_normal_drawbar_drop_db` | `f32` | 0.0 | no | Percussion Drawbar Drop (23) | dB, 0 is none, negative lowers | How far percussion at Normal lowers the drawbars. Recorded; the engine reads the parameter. |
| `Voicing.robbing` | `bool` | false | no | hidden | true or false | Whether the model has loudness robbing. Recorded; the engine's robbing is on when the Robbing Depth parameter is not 0. |
| `Voicing.robbing_depth_db` | `f32` | 0.0 | no | Robbing Depth (21) | dB, the gain at the most keys down | The depth of the robbing curve. Recorded; the engine reads the parameter. |

### `ComboVoicing` (the transistor generator)

One entry of `Voicing.combo`. The four entries of `level` and `pulse` are the
footages 16', 8', 4' and 2', in that order.

| Field | Type | Default | Read | Parameter | Unit and range | What it changes in the sound |
| --- | --- | --- | --- | --- | --- | --- |
| `ComboVoicing.level` | `[f32; FOOTAGES]` | 0.35, 1.0, 0.5, 0.25 (Vox Continental) | yes | hidden | linear gain 0 to 1; 0 is the tab in (silent) | The level of each footage before its drawbar. The drawbars are Drawbar 16', 8', 4' and 2'. |
| `ComboVoicing.pulse` | `[f32; FOOTAGES]` | 0.5, 0.25, 0.5, 0.25 (Vox Continental) | yes | hidden | pulse width, 0.5 is a square, 0.25 a pulse; the engine clamps to 0.01 to 0.99 | The pulse width of each footage's oscillator, so its harmonic content. |
| `ComboVoicing.filter` | `FilterShape` | `Lowpass { hz: 2200.0, q: 0.7 }` (Vox Continental) | yes | hidden | `Bypass`, `Lowpass`, `Highpass` or `Bandpass`, with `hz` (cutoff or centre) and `q` | The two-pole filter the summed transistor generator passes through. The shape is turned into coefficients for the host sample rate at `activate`. |
| `ComboVoicing.output` | `f32` | 0.275 (Vox Continental) | yes | hidden | linear gain | The voicing's output gain, set so a ten-note chord with every footage out peaks near -1.7 dBFS like the tonewheel's (measured by `tests/levels.rs`). |

`FilterShape` also has the constants `FLUTE` (lowpass, 2200 Hz, q 0.7), `REED`
(bandpass, 1400 Hz, q 1.2) and `STRINGS` (highpass, 180 Hz, q 0.7).
`ComboVoicing::default()` is `vox_continental()`.

## The shipped models

Each constructor starts from `Voicing::default()` and changes the fields below.
The sources are the ones the code comments cite: `src/tonegen.c` and
`src/tonegen.h` are setBfree's, the research notes are in the private
clonewheel research repository
(`research/clonewheel-research/notes/robbing-and-perc-cancel.md`, `docs/hammond-parameters-and-model.md`,
`docs/hammond-dsp-progress.md`, `docs/nord-c2d-study.md`).

| Constructor | Fields it sets | Source |
| --- | --- | --- |
| `Voicing::default()` | all of the defaults above | The placeholders the engine started with: sine wheels, no leakage, a flat taper, a flat level. `wheel_level`, `leakage` and `key_taper` are uniform placeholders (TODO(historical) in `src/voicing.rs`): the real wheels differ, nothing sourced was found. |
| `hammond_b3()` | `key_taper`: setBfree's 8' column, -7 dB below key index 17, -3.5 dB below 22, 0 dB below 37, +3.5 dB below 49, +7 dB from 49; `compartment_crosstalk` 0.01 | setBfree taper model `src/tonegen.c:565-577`, the five dB values `src/tonegen.c:132-137`; crosstalk `defaultCompartmentCrosstalk` `src/tonegen.c:311` and `wheelPairs` `src/tonegen.c:181-191`, `850-861`. setBfree tapers per key and bus; the engine has one gain per key, so the 8' bus column is used. |
| `hammond_c3()` | the same as `hammond_b3()` | No source names a difference the engine can express; the notes treat the B-3 and C-3 as one behavior (`robbing-and-perc-cancel.md:34`). |
| `setbfree_default()` | `perc_cancel_1ft` true, `perc_cancel_scope` `Always`, `perc_normal_drawbar_drop_db` 20 log10(0.60512) = -4.36, `robbing` true, `robbing_depth_db` -9.0, `compartment_crosstalk` 0.01 | `percTriggerBus` `src/tonegen.c:279`, cancel `src/tonegen.c:1601-1617` and `2163-2167`; `percDrawbarNormalGain` `src/tonegen.c:297`, applied `src/tonegen.c:3589`; `KEYCOMPRESSION` `src/tonegen.h:223`, table `src/tonegen.c:1871-1916`; crosstalk `src/tonegen.c:311`. Key click level, wheel level, leakage, waveform and taper stay the default's: setBfree's click is a burst length, not a level. |
| `hammond_xk_sk()` | `perc_cancel_1ft` true, `perc_cancel_scope` `PresetBOnly`, `perc_normal_drawbar_drop_db` -3.0 | `robbing-and-perc-cancel.md:34, 48` (cancel), `:68` (XK-5 preset B), `:39, 48` (Normal level -3 dB or 0 dB, so -3). Notes state no robbing (`:25`); leakage is a parameter defaulting to Off (`hammond-dsp-progress.md:808`). |
| `roland_vk_vr()` | `perc_cancel_1ft` true (the default) | "When percussion is on, the 1' pitch will not be produced", VK-8 manual p.28 (`robbing-and-perc-cancel.md:50`). The notes state no drawbar drop and no robbing. This model equals the default. |
| `nord_c2()` | `perc_cancel_1ft` true (the default) | The C2's "Perc Drawbar 9 Cancel" is optional (`robbing-and-perc-cancel.md:49`); the C2D panel names it `Perc DB9 Mut` (`nord-c2d-study.md:105`). The notes state no drawbar drop and no robbing. This model equals the default. |
| `ComboVoicing::vox_continental()` | level 0.35, 1.0, 0.5, 0.25; pulse 0.5, 0.25, 0.5, 0.25; filter `FLUTE`; output 0.275 | In the style of a Vox Continental from public descriptions; a starting point, not a measurement. |
| `ComboVoicing::farfisa_compact()` | level 0.8, 1.0, 0.9, 0.7; pulse 0.5 all; filter `STRINGS`; output 0.132 | In the style of a Farfisa Compact from public descriptions; a starting point, not a measurement. |

## A complete model

This is a whole model: every field of `Voicing` is stated, so nothing is left to
the default by accident. The numbers are illustrative, not measurements of any
instrument.

```rust
use oscairn_organ::voicing::{ComboVoicing, PercCancelScope, Voicing, Wave};
use oscairn_organ::wheels::{KEY_COUNT, OutOfRange, WHEEL_COUNT};

pub fn my_organ() -> Voicing<'static> {
    // A cycle with a second harmonic at one third of the fundamental's level,
    // 64 samples long; the engine band-limits it per wheel at activate.
    let cycle: Vec<f32> = (0..64)
        .map(|i| {
            let t = 2.0 * std::f32::consts::PI * i as f32 / 64.0;
            t.sin() + (2.0 * t).sin() / 3.0
        })
        .collect();
    Voicing {
        // Quieter top wheels: 1.0 for wheels 1-60, 0.8 for wheels 61-91.
        wheel_level: std::array::from_fn(|w| if w < 60 { 1.0 } else { 0.8 }),
        // A trace of quadrature leakage on every wheel.
        leakage: [0.002; WHEEL_COUNT],
        // A flat taper.
        key_taper: [1.0; KEY_COUNT],
        // The two lowest wheels use the table; the rest are sines.
        wave: std::array::from_fn(|w| if w < 2 { Wave::Cycle(cycle.clone()) } else { Wave::Sine }),
        noise_click: 0.5,
        sample_click: 0.0,
        clicks: None,
        combo: [ComboVoicing::vox_continental(), ComboVoicing::farfisa_compact()],
        out_of_range: OutOfRange::Extend,
        compartment_crosstalk: 0.01,
        perc_cancel_1ft: true,
        perc_cancel_scope: PercCancelScope::Always,
        perc_normal_drawbar_drop_db: -3.0,
        robbing: true,
        robbing_depth_db: -9.0,
    }
}
```

## Making your own model

What works today:

1. Add a constructor like `my_organ` above to `src/voicing.rs`, or write it in a
   test or example of your own: `Voicing` and its types are public.
   Starting from `Self::default()` with `..Self::default()` keeps every field you
   do not name at its default.
2. Take values from a source you can name, and say which in a comment next to
   them, as the shipped constructors do.
3. Use it: to hear it in the plugin, change the `Voicing::default()` in
   `plugin_activate` (`src/clap.rs`) and rebuild; to render it without the
   plugin, `activate` an `Engine` with it, as `tests/crosstalk.rs` does:

   ```rust
   let mut e = oscairn_organ::dsp::Engine::new();
   e.activate(48000.0, &my_organ());
   let params = oscairn_organ::params::Params::new();
   let (mut l, mut r) = ([0.0f32; 128], [0.0f32; 128]);
   e.note_on(60, 1.0, 0);
   e.render(&params, &mut l, &mut r);
   ```

4. Validate: `cargo test --locked --release` (what CI runs). The checks that look
   at a voicing are the length and finiteness test (`b3_tables_have_the_right_length_and_are_finite`
   in `src/voicing.rs`, which you can copy for your model), the fingerprint tests
   (`tests/fingerprint.rs`, `tests/range_fingerprint.rs`, which pin the default's
   output) and the level test (`tests/levels.rs`).
5. Document it: add a row to the shipped-models table above, and a row to the
   field table if you add a field. `tests/docs.rs` enforces the field list.

Not possible today: packaging a model as an asset, installing it into a
running host and selecting it from the plugin. There is no asset type and no
selector. The host's asset and package documentation (`docs/library-archive.md`
and RFC 0009 in oscairn/oscairn) describes asset libraries in general, such as
wavetables; it does not mention a voicing asset, and the organ does not read
one.

## Compatibility of saved states

Parameter state is what exists. `ORG1` state versions 1 to 6 load, with every
parameter they lack at its default (`src/state.rs`): version 1 lacks Percussion
Source (id 16) and everything after, version 2 lacks Key Click (17) and after,
version 3 lacks Generator Type (18) and Voicing (19), version 4 lacks Out of
Range (20) and after, version 5 lacks Robbing Depth (21) and after, version 6
lacks Percussion 1' Cancel (22) and Percussion Drawbar Drop (23). Version 7 is
the current one. An unknown version or a bad magic fails to load. A model is not
part of the state.
