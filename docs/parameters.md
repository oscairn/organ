# Parameters

The organ (`org.oscairn.organ`) has 28 CLAP parameters (27 live parameters plus
a hidden, read-only compatibility parameter at id 24). This file lists every
one. The table is checked against the code by `tests/docs.rs`: the ids, names,
minimums, maximums, defaults, stepped flags and layout pages must match
`src/params.rs` (`INFO`) and `Layouts/organ.json` and `Layouts/organ-compact.json`.
The "Unit / value labels" and "What it does" columns are not checked by a test.

The tonewheel voicing model is chosen through the host-drawn `item-picker`
element (`id: "voicing"`, type `org.oscairn.organ.voicing`) via
`oscairn.item-choice/draft-1` ([models.md](models.md#selecting)). Parameter 24
(`Tonewheel Model`) is kept hidden and read-only for 0.1.x saved-state
compatibility and does not drive the engine.

A parameter's id is its index in `INFO` and never moves: host automation and
saved states point at it. New parameters go at the end.

## How the host sees a parameter

- Every live parameter (0..23 and 25..27) is automatable; parameter 24 (`Tonewheel Model`)
  is hidden and read-only (`CLAP_PARAM_IS_HIDDEN | CLAP_PARAM_IS_STEPPED |
  CLAP_PARAM_IS_READONLY`). A stepped parameter carries `CLAP_PARAM_IS_STEPPED`
  and takes whole numbers.
- The CLAP `module` string of every parameter is empty. The grouping the user
  sees comes from the layout pages below, not from the parameter list.
- Inside the plugin a parameter is one `u32` in an atomic. A stepped parameter
  holds its value; a continuous one holds millionths, signed (Volume 0.7 is
  700000, Robbing Depth -9 dB is `(-9_000_000i32) as u32`). Every write goes
  through `clamp_raw`, which clamps to the range and rounds a stepped value, so
  a value outside the table cannot reach the engine.
- The saved state is `ORG1`, a version, one `u32` per parameter (versions 8 and
  9 reserve a 25th word for the retired Tonewheel Model parameter; version 10
  adds words 25..27 for Overdrive, Rotary Speaker and Rotary Speed), the voicing
  model's id and (from version 9) its SHA-256 (`src/state.rs`). The current
  version is 10. A state from version 1 to 7 has fewer parameters and no model;
  the parameters it lacks load at their defaults below and it plays the built-in
  model. A state with any other version, a bad magic or a bad id or hash fails
  to load. Loading a state keeps its values: the saved model gives the defaults,
  not the values.
- Value text: `value_to_text` and `text_to_value` use the labels in the table for
  the choice parameters (text is matched without regard to case), percentages
  (e.g. `70%`) for Volume and Overdrive, `Off`, `V1`..`V3`, `C1`..`C3` and
  `Pitch` for Vibrato/Chorus, `Slow`, `Fast` and `Brake` for Rotary Speed, and
  `-9.0 dB` for the two dB parameters. A drawbar, Percussion and Key Click show
  the plain number.

## Layout pages

Both layout files (`Layouts/organ.json`, full screen, and
`Layouts/organ-compact.json`, compact) have the same four pages:

| Page id | Title | Holds |
| --- | --- | --- |
| `main` | Organ | the interactive `OrganConsole` widget (nine Hammond-style drawbars, percussion rockers, scanner vibrato/chorus, 6550 tube amp drive & key click, Leslie 122/147 horn/rotor indicators & speed selector; falls back to host `drawbar` elements) plus quick tactile controls for scanner, overdrive, rotary speed, volume, percussion and key click |
| `voicing` | Voicing | generator, transistor voicing, out of range, tonewheel model, key click |
| `percussion` | Percussion | percussion switches, trigger, source, robbing depth, 1' cancel, drawbar drop |
| `rotary` | Amp & Rotary | overdrive, rotary speaker bypass, rotary speed |

Most controls on a page are shown only for one generator (Generator Type 0 is
the tonewheel, 1 the transistor). The "Shown for" notes are in the table.

## The table

"Model default" says whether the loaded voicing model sets the parameter's
default. The Default column is the built-in model's, which a fresh instance
has. See [models.md](models.md).

| Id | Name | Min | Max | Default | Stepped | Unit / value labels | Pages | Model default | What it does |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 0 | Drawbar 16' | 0 | 8 | 8 | yes | steps 0 (out) to 8 (full) | main | No | Level of the 16' drawbar (sub-octave, 12 wheels below the key). Shown for both generators; on the transistor generator it is the 16' footage tab. |
| 1 | Drawbar 5 1/3' | 0 | 8 | 8 | yes | steps 0 to 8 | main | No | Level of the 5 1/3' drawbar (wheel 7 above the key). Tonewheel only; not shown for the transistor generator. |
| 2 | Drawbar 8' | 0 | 8 | 8 | yes | steps 0 to 8 | main | No | Level of the 8' drawbar (the key's own wheel). On the transistor generator it is the 8' footage tab. |
| 3 | Drawbar 4' | 0 | 8 | 8 | yes | steps 0 to 8 | main | No | Level of the 4' drawbar (12 wheels above the key). On the transistor generator it is the 4' footage tab. |
| 4 | Drawbar 2 2/3' | 0 | 8 | 8 | yes | steps 0 to 8 | main | No | Level of the 2 2/3' drawbar (19 wheels above the key). Tonewheel only. |
| 5 | Drawbar 2' | 0 | 8 | 8 | yes | steps 0 to 8 | main | No | Level of the 2' drawbar (24 wheels above the key). On the transistor generator it is the 2' footage tab. |
| 6 | Drawbar 1 3/5' | 0 | 8 | 8 | yes | steps 0 to 8 | main | No | Level of the 1 3/5' drawbar (28 wheels above the key). Tonewheel only. |
| 7 | Drawbar 1 1/3' | 0 | 8 | 8 | yes | steps 0 to 8 | main | No | Level of the 1 1/3' drawbar (31 wheels above the key). Tonewheel only. |
| 8 | Drawbar 1' | 0 | 8 | 8 | yes | steps 0 to 8 | main | No | Level of the 1' drawbar (36 wheels above the key). Tonewheel only. Silent while Percussion is on and Percussion 1' Cancel is On. |
| 9 | Percussion | 0 | 1 | 0 | yes | 0 off, 1 on (shown as the number) | main, percussion | No | Turns the harmonic percussion on. Tonewheel only: the transistor generator has none. Shown for the tonewheel generator. |
| 10 | Percussion Harmonic | 0 | 1 | 0 | yes | 0 `2nd`, 1 `3rd` | main, percussion | No | Which wheel the percussion taps: `2nd` is the 4' wheel, `3rd` the 2 2/3' wheel. Shown for the tonewheel generator. |
| 11 | Percussion Decay | 0 | 1 | 0 | yes | 0 `Fast`, 1 `Slow` | main, percussion | No | The percussion's decay time constant: 0.9 s fast, 3.0 s slow (`PERC_FAST_S`, `PERC_SLOW_S`, `src/dsp.rs`; both marked TODO(historical) placeholders, not service-manual values). Shown for the tonewheel generator. |
| 12 | Percussion Level | 0 | 1 | 0 | yes | 0 `Soft`, 1 `Normal` | main, percussion | No | The percussion's peak level: 0.3 soft, 0.6 normal (`PERC_SOFT`, `PERC_NORMAL`; placeholders). At `Normal` the drawbars are also lowered by Percussion Drawbar Drop. Shown for the tonewheel generator. |
| 13 | Percussion Trigger | 0 | 1 | 0 | yes | 0 `Single`, 1 `Multi` | percussion | No | `Single` starts the percussion only on a key pressed with no other key held; `Multi` starts it on every key press. Shown for the tonewheel generator. |
| 14 | Vibrato/Chorus | 0 | 7 | 0 | yes | 0 `Off`, 1 `V1`, 2 `V2`, 3 `V3`, 4 `C1`, 5 `C2`, 6 `C3`, 7 `Pitch` | main | No | The scanner: a delay line swept at 6.9 Hz. V1-V3 are the vibrato, 0.36, 0.54 and 0.80 ms deep at every sample rate (8, 12 and 18 sections of the B-3's line box; about 8.5, 17 and 25 cents each way); C1-C3 mix the vibrato signal with the dry signal, at the same depths and wet mixes of 0.33, 0.5 and 0.67. `Pitch` is the transistor generator's pitch vibrato and leaves the scanner dry. Mixes and rate are placeholders (TODO(historical)). |
| 15 | Volume | 0 | 1 | 0.7 | no | linear gain 0 to 1, shown as a percentage | main | No | Output volume. |
| 16 | Percussion Source | 0 | 1 | 0 | yes | 0 `Wheel`, 1 `Oscillator` | percussion | No | Where the percussion tone comes from: the wheel (in phase with it) or a separate oscillator that restarts at phase 0 on each trigger. Shown for the tonewheel generator. |
| 17 | Key Click | 0 | 10 | 3 | yes | steps 0 (off) to 10 | main, voicing | No | Level of the key-on and key-off click, as a fraction of 10, times the share of the drawbars that are out (no click with every drawbar at 0). 10 with every drawbar out is the full click; 3 is about 20 dB under the tone's peak at 888000000. The default is a judgment call, no measured click level was found. The voicing's `noise_click` and `sample_click` scale the clicks on top of this. Tonewheel only. |
| 18 | Generator Type | 0 | 1 | 0 | yes | 0 `Tonewheel`, 1 `Transistor` | main, voicing | No | Which generator plays: the tonewheel generator (ninety-one wheels, percussion, key click, robbing) or the transistor (combo) generator (phase-locked divided squares through a filter, drawbars 16', 8', 4', 2' as footage tabs, no percussion, no key click, no robbing). A state saved before this parameter existed loads as tonewheel. |
| 19 | Voicing | 0 | 1 | 0 | yes | 0 `Vox Continental`, 1 `Farfisa Compact` | voicing | No | The transistor generator's voicing: footage levels, pulse widths and filter (`ComboVoicing`, see [models.md](models.md)). Shown for the transistor generator. This is not the voicing model; it picks one of the two `Voicing.combo` entries. |
| 20 | Out of Range | 0 | 1 | 0 | yes | 0 `Extend`, 1 `Fold` | voicing | Yes (`out_of_range`) | What a key outside the manual (C2-C7) plays. `Extend` goes on past the generator's ends with extra wheels built like the nearest real wheel of the same pitch class; `Fold` plays the nearest octave of the manual. Shown for the tonewheel generator; the transistor generator always folds. |
| 21 | Robbing Depth | -12 | 0 | -9 | no | dB, shown as `-9.0 dB` | percussion | Yes (`robbing_depth_db`) | Loudness robbing: the output gain falls as more keys are held. The curve is setBfree's key compression (0 dB at 0-1 keys, -1.16 dB at 2, about -5 dB at 10, then linear to -9 dB at 127); this parameter scales the whole curve by depth / -9, so -9 is the curve as setBfree has it, -12 is a third deeper and 0 is off. Tonewheel only. A state from before this parameter existed loads at -9. |
| 22 | Percussion 1' Cancel | 0 | 1 | 1 | yes | 0 `Off`, 1 `On` | main, percussion | Yes (`perc_cancel_1ft`) | With On, the 1' drawbar is silent on every key while Percussion is on, as on a B-3. With Off it sounds. A state from before this parameter existed loads On. |
| 23 | Percussion Drawbar Drop | -6 | 0 | -3 | no | dB, shown as `-3.0 dB` | percussion | Yes (`perc_normal_drawbar_drop_db`) | How far every drawbar drops while Percussion is on at level `Normal`, in dB. Percussion's own level is untouched; at `Soft` the drawbars are not lowered. 0 is no drop. A state from before this parameter existed loads at -3. |
| 24 | Tonewheel Model | 0 | 63 | 0 | yes | legacy model index (hidden, read-only) | none | No | Hidden read-only compatibility parameter retained so 0.1.x saved states pass parameter-compatibility checks; voicing selection uses the `voicing` item picker (`oscairn.item-choice/draft-1`). |
| 25 | Overdrive | 0 | 1 | 0 | no | 0% to 100% | main, rotary | Yes (`amp.drive`) | Tube amp (AO-28 / 6550) asymmetric overdrive and bass-driven power-supply sag depth. 0% bypasses the tube stage. |
| 26 | Rotary Speaker | 0 | 1 | 0 | yes | 0 `Off`, 1 `On` | main, rotary | Yes (`rotary.enabled`) | Enables or bypasses the built-in Leslie rotary speaker cabinet, crossover, polar beaming and dual-mic stereo simulation. |
| 27 | Rotary Speed | 0 | 2 | 0 | yes | 0 `Slow`, 1 `Fast`, 2 `Brake` | main, rotary | No | Leslie rotary speaker speed target: Chorale (slow), Tremolo (fast) or Brake (stop), with independent horn and bass-drum inertia ramps. |

## Parameters that have a model field

Six parameters take their default from the loaded voicing model
(`Voicing`, `src/voicing.rs`):

| Parameter | Model field |
| --- | --- |
| Out of Range (20) | `out_of_range` |
| Robbing Depth (21) | `robbing_depth_db` |
| Percussion 1' Cancel (22) | `perc_cancel_1ft` |
| Percussion Drawbar Drop (23) | `perc_normal_drawbar_drop_db` |
| Overdrive (25) | `amp.drive` |
| Rotary Speaker (26) | `rotary.enabled` |

When a model is chosen via the host's picker (`oscairn.item-choice/draft-1`),
these six are set to the model's values, their defaults become the model's,
and the plugin asks the host to read the parameters' info and values again
(`CLAP_PARAM_RESCAN_INFO | CLAP_PARAM_RESCAN_VALUES`). When a state is loaded, its values stay and only the
defaults move to its model's. The engine reads the parameters, never the model
fields, so an edited value is what plays. Key Click (17) has no model field for
its level; the model scales the click with `noise_click`.
