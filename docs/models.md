# Voicing models

A voicing model is the part of the organ's sound that belongs to an instrument
rather than to the engine: the per-wheel level and leakage, the per-key taper,
the wheel waveforms, the key clicks, the compartment crosstalk, the
transistor generator's tabs and filter, and the defaults of the parameters an
instrument sets (percussion 1' cancel, percussion drawbar drop, loudness
robbing, out of range). In the code it is the `Voicing` struct in
`src/voicing.rs`. The engine prepares it at `Engine::activate` (`src/dsp.rs`)
and takes a new one while keys sound with `Engine::take_voicing`.

The parameters are in [parameters.md](parameters.md). A voicing model may also
specify the built-in tube overdrive and Leslie rotary speaker character
(`overdrive` and `rotary` below), alongside the standalone rotary effect in
[oscairn/effects](https://github.com/oscairn/effects).

## What a model is

A model is a **library item**, not compiled code: a folder
`<Name>.ovoicing` holding one document, `voicing.json`, a JSON object of format
`org.oscairn.organ.voicing` (which is also the item type's id), version 1,
read by `src/model.rs`. `docs/voicing.schema.json` is its schema. The organ
reads only this layout: a flat `.json` file is not a model. The type is
declared by the required library part `org.oscairn.organ.types`
(`Types/org.oscairn.organ/voicing.json`), so it is known even when no model
is installed (oscairn RFC 0052).

The one model in the code is the **built-in** model, `Voicing::default()`,
id `org.oscairn.organ.oscairn`, name `Oscairn`: what the organ plays with no
model installed, and the value of every field a document leaves out. Its old
id, `org.oscairn.organ.default`, is an alias: a saved state that names it
loads the built-in model.

The host draws the voicing picker from the layout's `item-picker` element and
hands each choice to the plugin through `oscairn.item-choice/draft-1`
([Selecting](#selecting)); on state load the plugin resolves saved model ids
against the models listed by the host or beside the plugin
([Installing](#installing)).

## The file format

```json
{
  "format": "org.oscairn.organ.voicing",
  "version": 1,
  "info": {"id": "com.example.organ.bright", "name": "Bright", "description": "", "tags": [], "color": "", "revision": "", "parent": "", "hash": "", "origin": null}
}
```

That is a whole, valid model: the built-in model under another name. The
rules, which the reader (`src/model.rs`) and the schema both apply:

- The document is a JSON object of at most 1 MiB (`MAX_FILE_BYTES`).
- `format` must be `org.oscairn.organ.voicing` and `version` must be 1;
  anything else is refused, naming what it found. A document of another
  plugin's model type is never read as an organ voicing.
- `info` is the item's info block, as a Performance's, with every member
  present (`id`, `name`, `description`, `tags`, `color`, `revision`, `parent`,
  `hash`, `origin`). A publisher may leave `revision`, `parent` and `hash`
  empty and `origin` null: the library makes them when it saves or copies the
  item. Write `"info"` straight after `"version"`, as the library edits it in
  place.
- A member the format does not define is refused (`unknown field ...`), as the
  host's own file readers refuse them.
- Every member is checked for its type, range and length, and an array for
  its exact length. A value out of range is refused, not clamped.
- A member left out takes the built-in model's value, so a file written
  before a member existed still loads.
- The error names the file, the member (with its index in an array) and the
  allowed range, for example `robbing_depth_db is -20: -12 to 0`.

Not checked: a member given twice (JSON parsers keep the last one; so does
this one).

`tests/docs.rs` fails if this table and `docs/voicing.schema.json` disagree
on a member, whether it is required, its type or its range, and
`tests/models.rs` fails if the schema and the reader do not name the same
members or do not refuse the same bad files.

| Member | Type | Required | Range | Meaning |
| --- | --- | --- | --- | --- |
| `format` | const | yes | `"org.oscairn.organ.voicing"` | What the document is. |
| `version` | const | yes | `1` | The format version. |
| `info` | object | yes | every member required: `id` (1 to 64 characters: letters, digits, `.`, `-`, `_`), `name` (1 to 256 bytes, no control characters), `description` (at most 4096 bytes), `tags` (at most 32, each 1 to 64 bytes), `color` (`#rrggbb` or empty), `revision`, `parent`, `hash` (text, empty allowed), `origin` (null or an object) | The item's identity and name. Saved states name the model by `info.id`, so it must not change once a model is shared. `name` is what the plugin shows; `description` is free text for where the values come from, which the engine does not read. |
| `wheel_level` | array | no | 91 numbers, 0 to 4 | `Voicing.wheel_level`, wheels 1 to 91. |
| `leakage` | array | no | 91 numbers, 0 to 1 | `Voicing.leakage`. |
| `key_taper` | array | no | 61 numbers, 0 to 4 | `Voicing.key_taper`, keys C2 to C7. |
| `wave` | array | no | at most 91 entries `{"wheel": 1 to 91, "cycle": 2 to 4096 numbers, -1 to 1}`, each wheel at most once | `Voicing.wave`: the wheels that play a single cycle. A wheel not listed is a sine. |
| `noise_click` | number | no | 0 to 4 | `Voicing.noise_click`. |
| `combo` | array | no | 2 entries, each `{"level": 4 numbers 0 to 1, "pulse": 4 numbers 0.01 to 0.99, "filter", "output": 0 to 4}`; `filter` is `{"type": "bypass"}` or `{"type": "lowpass"`, `"highpass"` or `"bandpass", "hz": 20 to 20000, "q": 0.1 to 20}` | `Voicing.combo`: Vox Continental, then Farfisa Compact, each entry whole. A cutoff above 0.45 times the sample rate is taken as 0.45 times it. |
| `out_of_range` | enum | no | `"extend"` or `"fold"` | `Voicing.out_of_range`. |
| `compartment_crosstalk` | number | no | 0 to 0.5 | `Voicing.compartment_crosstalk`. |
| `perc_cancel_1ft` | boolean | no | true or false | `Voicing.perc_cancel_1ft`. |
| `perc_normal_drawbar_drop_db` | number | no | -6 to 0 | `Voicing.perc_normal_drawbar_drop_db`; the range is the parameter's. |
| `robbing_depth_db` | number | no | -12 to 0 | `Voicing.robbing_depth_db`; the range is the parameter's. |
| `drawbar_law` | array | no | 9 numbers, 0 to 1; the first 0, the last 1, never decreasing | `Voicing.drawbar_law`: the gain at drawbar position 0 to 8 relative to position 8. |
| `foldback_db_per_octave` | number | no | -12 to 0 | `Voicing.foldback_db_per_octave`: the attenuation of the generator's ladder fold, in dB per octave folded; 0 is none. |
| `lowest_wheel` | integer | no | 1 to 13 | `Voicing.lowest_wheel`: the lowest wheel the drawbars play; a tap below it folds up an octave. Organ 0.2.4 and older refuse a file with this member. |
| `key_click_model` | object | no | `contact_bounce` (0 to 2), `bounce_spread_ms` (0.1 to 3), `transformer_hz` (400 to 6000), `transformer_q` (0.3 to 6), `transformer_sag` (0 to 0.5) | `Voicing.key_click_model`: per-busbar silver-palladium contact bounce and matching-transformer sag. |
| `amp` | object | no | `drive` (0 to 1), `asymmetry` (0 to 1), `sag` (0 to 1), `pre_emphasis_hz` (100 to 2000), `tone_lpf_hz` (1500 to 12000), `shaper_curve` (9 numbers, 0 to 1, never decreasing) | `Voicing.amp`: AO-28 / 6550 tube amp asymmetric overdrive and bass-driven power-supply sag. |
| `rotary` | object | no | `enabled` (bool), `crossover_hz` (200 to 2000), rotor speeds/ramps, `horn_polar_curve` (8 numbers, 0 to 2), `horn_bright_hz`, `mic_distance`, `mic_angle_deg`, `cabinet_resonance_hz`, `cabinet_resonance_db`, `cabinet_air` | `Voicing.rotary`: Leslie rotary speaker cabinet, crossover, polar pattern and dual-mic stereo model. |

The ranges of the tables (`wheel_level`, `leakage`, `key_taper`,
`noise_click`, `combo.output`) are bounds against nonsense, not measured
limits: 4 is +12 dB.


## The fields

Every field of `Voicing` and of `ComboVoicing` has a row. `tests/docs.rs` fails
if a field is added to or removed from either struct without a row here, if a
row's type differs from the source, or if a scalar field's default here differs
from `Voicing::default()` or `ComboVoicing::default()`.

"Hidden" means the field is model-only: no CLAP parameter exposes it. A field
marked with a parameter is the model's counterpart of that parameter: a model
gives that parameter its default. "Read" says whether the engine reads the
field on `main`; "as the parameter's default" means it reaches the sound
through its parameter. The file member of each field has the field's name; its range
in a file is in [the file format](#the-file-format) above.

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
| `Voicing.sample_click` | `f32` | 0.0 | yes | hidden | linear gain; 0.0 is no sampled click | Level of the recorded key clicks from `clicks`, on the same Key Click level. Not in the file format: a file cannot carry clicks yet (they come as OSP sample references), and without clicks the level changes nothing. |
| `Voicing.clicks` | `Option<&'a dyn ClickBank>` | none | yes | hidden | a bank with one key-on and one key-off clip per MIDI key, any sample rate | The recorded key-on and key-off clips (`ClickBank`; `MemoryClickBank` is the in-memory one). They are resampled to the host rate at `activate`. A key without a clip has no sampled click. At most 16 sampled clicks sound at once; a seventeenth steals the oldest. Not in the file format yet (see `sample_click`). |
| `Voicing.combo` | `[ComboVoicing; 2]` | `[vox_continental(), farfisa_compact()]` | yes | hidden (the Voicing parameter picks the entry) | two entries | The transistor generator's two voicings. Index 0 is `Vox Continental`, index 1 `Farfisa Compact`. See `ComboVoicing` below. |
| `Voicing.out_of_range` | `OutOfRange` | Extend | as the parameter's default | Out of Range (20) | `Extend` or `Fold`; file: `"extend"` or `"fold"` | What the tonewheel generator plays for a key outside C2-C7. A model load sets the parameter to it and makes it the default; the engine plays the parameter. |
| `Voicing.compartment_crosstalk` | `f32` | 0.0 | yes | hidden | fraction of the partner wheel mixed in; 0.01 is -40 dB; 0.0 is off | Each wheel sounds at (1 - level) of its own gain plus level of its compartment partner's gain (`WHEEL_PAIR`, src/wheels.rs). Wheels 37-41 have no partner. |
| `Voicing.perc_cancel_1ft` | `bool` | true | as the parameter's default | Percussion 1' Cancel (22) | true or false | Whether percussion silences the 1' drawbar. A model load sets the parameter to it and makes it the default; the engine plays the parameter. Source of the default: Hammond's manuals (XK-2 p.31, B-3/C-3/RT-3). |
| `Voicing.perc_normal_drawbar_drop_db` | `f32` | -3.0 | as the parameter's default | Percussion Drawbar Drop (23) | dB, -6 to 0; 0 is none | How far percussion at Normal lowers the drawbars. A model load sets the parameter to it and makes it the default; the engine plays the parameter. Source of the default: the XK-2's Percussion Drawbar Level, -3 dB (XK-2 manual p.32). |
| `Voicing.robbing_depth_db` | `f32` | -9.0 | as the parameter's default | Robbing Depth (21) | dB, -12 to 0; 0 is no robbing | The depth of the robbing curve. A model load sets the parameter to it and makes it the default; the engine plays the parameter. Source of the default: setBfree's key compression table, 0 to -9 dB (src/tonegen.c:1871-1916). |
| `Voicing.drawbar_law` | `[f32; 9]` | 0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875, 1.0 | yes | hidden | linear gain, 9 entries, 0 to 1; the first 0, the last 1, never decreasing | The gain a drawbar at position 0 to 8 gives relative to position 8. The default is the engine's own law, `n/8`. |
| `Voicing.foldback_db_per_octave` | `f32` | 0.0 | yes | hidden | dB per octave folded, -12 to 0; 0 is none | The attenuation of the generator's ladder fold: each octave a drawbar's tap is folded back by plays this many dB quieter. The default 0 leaves every model written before this field unchanged. The Out of Range parameter's Fold (a key outside the manual playing the nearest octave inside) is a different thing and is not attenuated. |
| `Voicing.lowest_wheel` | `u8` | 1 | yes | hidden | wheel number, 1 to 13 | The lowest wheel the drawbars play: a tap below it folds up an octave. Only the 16' bar reaches wheels 1-12 from the manual, on its lowest twelve keys; at 13 it repeats wheels 13-24 there. The default 1 leaves every model written before this field unchanged. |
| `Voicing.key_click_model` | `KeyClickModel` | `KeyClickModel::default()` (`contact_bounce: 0.0`) | yes | hidden | object of 5 numeric fields | Per-busbar silver-palladium key-click contact bounce timing, matching-transformer bandpass resonance and inductive transient sag. Off by default for backwards compatibility. |
| `Voicing.amp` | `AmpModel` | `AmpModel::default()` (`drive: 0.0`) | yes | Overdrive (25) | object with 9-point transfer curve and 5 numeric fields | AO-28 / 6550 asymmetric tube overdrive, bass-driven power-supply sag, pre-emphasis and post-tube tone roll-off. `drive` sets the Overdrive parameter default. |
| `Voicing.rotary` | `RotaryModel` | `RotaryModel::direct()` (`enabled: false`) | yes | Rotary Speaker (26) | object with 8-point polar curve and 20 numeric/bool fields | Leslie 122/147 rotary speaker cabinet with Linkwitz-Riley crossover, independent horn/drum ramps, asymmetric Doppler, directional polar beaming, plywood resonance, early reflections and dual-mic stereo spacing. |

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

`Voicing::default()` is not setBfree's voicing: setBfree sets
`compartment_crosstalk` 0.01 and a percussion drawbar drop of -4.3631697 dB, the
built-in model 0 and -3 dB. So setBfree stays an item. It is not in the release yet
(see [Packaging](#packaging)).

**Maker voicings are published as separate packages**, not as parts of the
organ's package. The Hammond (B-3, C-3, XK/SK), Korg (CX-3), Roland (VTW) and
Nord (C2D, Organ 3) voicings are kept in this repository in the same item layout, under
`Models/hammond/`, `Models/korg/`, `Models/roland/` and `Models/nord/`, and
`tests/models.rs` reads every one of them, so they stay
valid; the organ's release (`tools/release/release.conf`) does not include them.

Each document states only what its sources give; everything else is the
built-in model's. The sources are in each document's `info.description`. `src/tonegen.c` and
`src/tonegen.h` are setBfree's; the Hammond figures come from the Hammond
XK-2 and XK-5 manuals, the Korg CX-3 figures from a study of the instrument's
level data, the Roland VTW figures from measurements of the voice, and
the Nord C2D and Organ 3 figures from their OS 1.12 and 1.00.
`tests/models.rs`
checks every number below against its source, except the Korg CX-3's fitted
arrays: the 549 levels they are fitted to are not in this repository, so it
checks only their normalization and that Mellow's top wheels are the quieter.

| Document | Id | Name | Members it sets | Source |
| --- | --- | --- | --- | --- |
| (built in) | `org.oscairn.organ.oscairn` | Oscairn | none: every field's default above | Sine wheels, no leakage, a flat taper and a flat level are placeholders (TODO(historical) in `src/voicing.rs`): no sourced values were found. The three parameter defaults are sourced in the field table. |
| `Models/hammond/Hammond B-3.ovoicing/voicing.json` | `org.oscairn.organ.hammond-b3` | Hammond B-3 | `key_taper`: setBfree's 8' bus column, -7 dB below key 17, -3.5 dB below 22, 0 dB below 37, +3.5 dB below 49, +7 dB from 49; `compartment_crosstalk` 0.01; `perc_cancel_1ft` true; `perc_normal_drawbar_drop_db` -3; `robbing_depth_db` -9 | Taper `src/tonegen.c:565-577`, its dB values `:132-137` (setBfree tapers per key and bus; the engine has one gain per key, so the 8' column is used); crosstalk `src/tonegen.c:311`; cancel and drop: Hammond XK-2 manual pp.31-32, which describes the original organs (`robbing-and-perc-cancel.md:34, 39`); robbing: no measurement of a B-3 exists, setBfree's table (`src/tonegen.c:1871-1916`) is the only figure (`robbing-and-perc-cancel.md:15, 21`). |
| `Models/hammond/Hammond C-3.ovoicing/voicing.json` | `org.oscairn.organ.hammond-c3` | Hammond C-3 | the same as the B-3 | No source names a difference the engine can express; Hammond's manuals name them together (`robbing-and-perc-cancel.md:34`). |
| `Voicings/setBfree.ovoicing/voicing.json` | `org.oscairn.organ.setbfree` | setBfree | `perc_cancel_1ft` true, `perc_normal_drawbar_drop_db` 20 log10(0.60512) = -4.3631697, `robbing_depth_db` -9, `compartment_crosstalk` 0.01 | `percTriggerBus` `src/tonegen.c:279`, cancel `:1601-1617`; `percDrawbarNormalGain` `:297`, applied `:3589`; `KEYCOMPRESSION` `src/tonegen.h:223`, table `src/tonegen.c:1871-1916`; crosstalk `:311`. Click, wheel level, leakage, waveform and taper stay built in: setBfree's click is a burst length, not a level. |
| `Models/hammond/Hammond XK-SK.ovoicing/voicing.json` | `org.oscairn.organ.hammond-xk` | Hammond XK/SK | `perc_cancel_1ft` true, `perc_normal_drawbar_drop_db` -3, `robbing_depth_db` 0 | Cancel `robbing-and-perc-cancel.md:34, 48`; Percussion Drawbar Level -3 dB or 0 dB, so -3 (`:39, 48`); no robbing found (`:25`); Leakage Level defaults to Off (`hammond-dsp-progress.md:808`). |
| `Models/korg/Korg CX-3.ovoicing/voicing.json` | `org.oscairn.organ.korg-cx3` | Korg CX-3 | `wheel_level` and `key_taper`: fitted to the CX-3's Bright level curve; `drawbar_law`: steps 0, 2, 5, 12, 20, 38, 65, 90, 127, gain (step + 1)/128 above 0; `foldback_db_per_octave` 0; `compartment_crosstalk` 0.0048; `perc_cancel_1ft` true; `robbing_depth_db` -6.3 | From a study of the CX-3's (system version 2.00) own level data. It has a level for each key and drawbar (549); the arrays are the least-squares fit in dB of one gain per wheel and one per key, 1.9 dB rms off (flat arrays: 4.2 dB). Crosstalk is the rms of its per-wheel levels; the robbing depth is the engine curve's best fit for 2 to 10 held keys. The percussion drawbar drop is a player setting there with no default, so the built-in value stays; the document's description lists the rest. |
| `Models/korg/Korg CX-3 Mellow.ovoicing/voicing.json` | `org.oscairn.organ.korg-cx3-mellow` | Korg CX-3 Mellow | `wheel_level` and `key_taper`: fitted to the CX-3's Mellow level curve; `drawbar_law`: steps 0, 2, 5, 12, 20, 38, 65, 90, 127, gain (step + 1)/128 above 0; `foldback_db_per_octave` 0; `compartment_crosstalk` 0.0048; `perc_cancel_1ft` true; `robbing_depth_db` -6.3 | From a study of the CX-3's (system version 2.00) own level data. It has a level for each key and drawbar (549); the arrays are the least-squares fit in dB of one gain per wheel and one per key, 2.6 dB rms off (flat arrays: 6.2 dB). Crosstalk is the rms of its per-wheel levels; the robbing depth is the engine curve's best fit for 2 to 10 held keys. The percussion drawbar drop is a player setting there with no default, so the built-in value stays; the document's description lists the rest. |
| `Models/roland/Roland VTW.ovoicing/voicing.json` | `org.oscairn.organ.roland-vtw` | Roland VTW | `wheel_level`: the VK7Wheel set, 0.00 dB for wheels 1-12 and -4.15 dB for wheels 13-91; `drawbar_law`: the drawbar law D (0, 3, 6, 12, 21, 38, 63, 89, 127 of 127); `perc_cancel_1ft` false, `perc_normal_drawbar_drop_db` -5.36; `foldback_db_per_octave` -3.0103 | From measurements of the Roland VTW voice: the VK7Wheel set's per-wheel record levels; the drawbar law D (0, 3, 6, 12, 21, 38, 63, 89, 127 of 127), which the file's `drawbar_law` sets; each foldback octave -3 dB, which the file's `foldback_db_per_octave` sets; the 1' bar is never switched, so there is no 1' cancel; with percussion normal the other bars drop by 20 log10(34/63) = -5.36 dB against percussion off at the initial percussion level (the high-wheel end of a per-wheel drop that reaches -7.7 dB at the low wheels). Percussion sounds on the 4' or 2 2/3' wheel, as the engine's. Not expressible in the format, so the built-in values stay for them (the document's description lists them): the per-key-and-bar powers that sum per wheel, the per-wheel fineTune, the three leakage voices, the key click law, the per-wheel drop and the percussion envelope. The Roland wheel waveforms are not available, so the model uses the engine's own wheel waveforms (sine). |
| `Models/nord/Nord C2D.ovoicing/voicing.json` | `org.oscairn.organ.nord-c2d` | Nord C2D | `drawbar_law`: 0, 3, 6, 13, 22, 39, 62, 87, 127 of 127; `wheel_level`: each wheel's level with one contact closed, over the geometric mean of the 91; `key_taper`: the 8' column, over its geometric mean; `wave`: one cycle each for wheels 1-12, 13-17, 18-24 and 25-91; `perc_cancel_1ft` false; `perc_normal_drawbar_drop_db` 20 log10(0.7) = -3.10; `lowest_wheel` 13 | The B3 organ model of the Nord C2D, OS 1.12; the Electro 6, Electro 7, Stage 4 and Organ 3 hold the same wheel levels, loading, taper and drawbar law, and differ in the cycle of wheel 17 (next row). `perc_cancel_1ft`: a menu setting whose default the C2D manual gives as Off. The C2D tapers per key and bar and the engine has one gain per key, so the 8' column is used and the other bars differ from it by up to 15 dB on single keys. Not expressible in the format, so the built-in values stay for them (the document's description lists them): the loading per wheel, the crosstalk of the vintage modes, the key click, the percussion levels and decays, the vibrato and chorus. |
| `Models/nord/Nord Organ 3.ovoicing/voicing.json` | `org.oscairn.organ.nord-organ3` | Nord Organ 3 | the same as the C2D, but `wave`: one cycle each for wheels 1-12, 13-16, 17-24 and 25-91, so wheel 17 has the second harmonic at -19.0 dB instead of -15.7 dB | The B3 organ model of the Nord Organ 3, OS 1.00. The Stage 4 (OS 1.68) holds the same values, so it has no file of its own: this one is its tonewheels too. `perc_cancel_1ft`: a setting on the Organ 3 whose default its manual does not give, so the C2D's false. Not expressible: the same as for the C2D. |
| `Models/hammond/1959 Vintage B-3 + Leslie 122.ovoicing/voicing.json` | `org.oscairn.organ.vintage-b3-122` | 1959 Vintage B-3 + Leslie 122 | B-3 taper, warm wheel-level/leakage profile, 9-busbar contact bounce + AO-28 sag, warm 6550 tube amp (`drive: 0.28`), Leslie 122 cabinet (`800 Hz` crossover, wooden resonance, 120 deg dual mics) | Curated data-driven vintage 1959 B-3 + Leslie 122 voicing for jazz and gospel playing. |
| `Models/hammond/Rock C-3 + Leslie 147.ovoicing/voicing.json` | `org.oscairn.organ.rock-c3-147` | Rock C-3 + Leslie 147 | C-3 taper, punchy upper-mid wheel balance, aggressive 9-busbar contact snap, hard-driven 6550 tube crunch (`drive: 0.62`), brighter close-miked Leslie 147 cabinet (`820 Hz` crossover, 135 deg mics) | Curated data-driven classic rock C-3 + Leslie 147 voicing for driven rock and blues riffs. |
| `Models/hammond/Clean Studio A-100.ovoicing/voicing.json` | `org.oscairn.organ.studio-a100` | Clean Studio A-100 | Tighter studio tonewheel taper, low crosstalk, crisp short contact bounce, high-headroom preamp (`drive: 0.12`), balanced room-miked Leslie 122 cabinet | Curated data-driven clean studio A-100 console voicing for crisp percussion and lush C3 chorus. |
| `Voicings/60s Combo Organ.ovoicing/voicing.json` | `org.oscairn.organ.combo-60s` | 60s Combo Organ | Bright reedy Vox Continental and Farfisa Compact transistor divider tabs, narrow-pulse harmonic voicing, warm combo amp grit (`drive: 0.22`), Direct/DI rotary bypass | Curated data-driven 1960s transistor combo organ voicing (Vox Continental / Farfisa Compact character). |
| `ComboVoicing::vox_continental()` | (in every model) | | level 0.35, 1.0, 0.5, 0.25; pulse 0.5, 0.25, 0.5, 0.25; filter `FLUTE`; output 0.275 | In the style of a Vox Continental from public descriptions; a starting point, not a measurement. |
| `ComboVoicing::farfisa_compact()` | (in every model) | | level 0.8, 1.0, 0.9, 0.7; pulse 0.5 all; filter `STRINGS`; output 0.132 | In the style of a Farfisa Compact from public descriptions; a starting point, not a measurement. |

Roland VK/VR and Yamaha YC models are still not shipped: the sources give nothing
for them beyond the built-in model's values (the 1' cancel), so a file would be
the built-in model under another name. They come when their research gives
real values.

## A complete model

Every member is stated, so nothing is left to the built-in model by accident.
The numbers are illustrative, not measurements of any instrument. The arrays
are written out in full, as a file must have them (`tests/docs.rs` reads this
block with the organ's reader, so it stays valid).

```json
{
  "format": "org.oscairn.organ.voicing",
  "version": 1,
  "info": {"id": "com.example.organ.worked-example", "name": "Worked example", "description": "Illustrative values only: quieter top wheels, a trace of leakage, a flat taper, two low wheels on a table.", "tags": [], "color": "", "revision": "", "parent": "", "hash": "", "origin": null},
  "wheel_level": [
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 0.8, 0.8, 0.8, 0.8,
    0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8,
    0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8, 0.8
  ],
  "leakage": [
    0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002,
    0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002,
    0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002,
    0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002,
    0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002,
    0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002, 0.002
  ],
  "key_taper": [
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0
  ],
  "wave": [
    {"wheel": 1, "cycle": [
      0.0, 0.2582, 0.4947, 0.6908, 0.8323, 0.9115, 0.9277, 0.8866,
      0.8, 0.6826, 0.5506, 0.4188, 0.299, 0.1981, 0.1176, 0.054,
      0.0, -0.054, -0.1176, -0.1981, -0.299, -0.4188, -0.5506, -0.6826,
      -0.8, -0.8866, -0.9277, -0.9115, -0.8323, -0.6908, -0.4947, -0.2582
    ]},
    {"wheel": 2, "cycle": [
      0.0, 0.2582, 0.4947, 0.6908, 0.8323, 0.9115, 0.9277, 0.8866,
      0.8, 0.6826, 0.5506, 0.4188, 0.299, 0.1981, 0.1176, 0.054,
      0.0, -0.054, -0.1176, -0.1981, -0.299, -0.4188, -0.5506, -0.6826,
      -0.8, -0.8866, -0.9277, -0.9115, -0.8323, -0.6908, -0.4947, -0.2582
    ]}
  ],
  "noise_click": 0.5,
  "combo": [
    {"level": [0.35, 1.0, 0.5, 0.25], "pulse": [0.5, 0.25, 0.5, 0.25], "filter": {"type": "lowpass", "hz": 2200, "q": 0.7}, "output": 0.275},
    {"level": [0.8, 1.0, 0.9, 0.7], "pulse": [0.5, 0.5, 0.5, 0.5], "filter": {"type": "highpass", "hz": 180, "q": 0.7}, "output": 0.132}
  ],
  "out_of_range": "extend",
  "compartment_crosstalk": 0.01,
  "perc_cancel_1ft": true,
  "perc_normal_drawbar_drop_db": -3.0,
  "robbing_depth_db": -9.0
}
```

The first wheel's cycle is a sine with its second harmonic at a third of its
level, 32 samples long, scaled to stay within -1 to 1; the engine band-limits
it per wheel at `activate`.

## Making your own model

1. Make a folder `<Name>.ovoicing` holding a `voicing.json`: copy a shipped
   document or the example above and give it your own `info.id` (a
   reverse-DNS name you control, such as `com.example.organ.mine`) and
   `info.name`. The id is how a saved state finds the model again, so keep it
   once the model is in use.
2. Change the members whose values you have a source for, and say where each
   comes from in `info.description`, as the shipped documents do. Leave out
   what you have no value for: it stays the built-in model's.
3. A table is in its native order: `wheel_level`, `leakage` and `wave` by
   wheel 1 to 91 (C1 to F#8), `key_taper` by key C2 to C7. Gains are linear
   multipliers, not dB.

## Validating

```sh
cargo run --release --bin voicing-check -- "My Organ.ovoicing/voicing.json"
```

prints `<path>: ok, <id> "<name>"`, or `refused:` and what is wrong, with the
same reader the plugin uses, and exits non-zero when a document is refused.
Any JSON Schema 2020-12 validator can also check a document against
`docs/voicing.schema.json`; the reader is the reference (the schema cannot say
that a wheel is listed once in `wave`).

In this repository `cargo test --locked --release` (what CI runs) also reads
every item in `Voicings/` and the folders under `Models/` with the
reader and the schema (`tests/models.rs`) and checks the shipped numbers
against their sources.

## Packaging

The organ's package ships one library, the **init library**
`org.oscairn.organ.init`, in the shape the other plugins use (`init` and
`dependencies.packages` in the release manifest). It holds the declaration of
the item type, `Types/org.oscairn.organ/voicing.json`, so the type is known
with no model installed (oscairn RFC 0052), and one Sound, `Init`: the organ
at its defaults. `tools/release/init_library.py` builds it from the built
plugin; `INIT_*` in `tools/release/release.conf` names it.

The voicing items are published as separate **model packages** (`kind: "models"`,
oscairn RFC 0052) from this repository, each with its own tag prefix and config
under `tools/release/models/`:

- `org.oscairn.organ.setbfree` (`setbfree-vX.Y.Z`, from `Voicings/`)
- `org.oscairn.organ.hammond` (`hammond-vX.Y.Z`, from `Models/hammond/`)
- `org.oscairn.organ.korg` (`korg-vX.Y.Z`, from `Models/korg/`)
- `org.oscairn.organ.roland` (`roland-vX.Y.Z`, from `Models/roland/`)
- `org.oscairn.organ.nord` (`nord-vX.Y.Z`, from `Models/nord/`)

Each model package declares a soft `modelsFor` link to `org.oscairn.organ`
(never a hard dependency) and ships a deterministic zip of `Items/org.oscairn.organ.voicing/<Name>.ovoicing/`
folders. Publish `org.oscairn.organ` before importing any model package so the
packages repository already knows the `org.oscairn.organ.voicing` type.

## Installing

The organ lists its models on the main thread, when an instance starts and
when it loads a state, never in `process`.

- **Under Oscairn** (a host with `oscairn.assets/draft-5`): the installed
  items of type `org.oscairn.organ.voicing` the host lists
  (`item_count` and `item_get`), in the host's order, whichever library holds
  them. An item the host lists with an id the built-in model has is left out.
- **Under any other CLAP host** (no draft 5): the folders `Voicings` and
  `Voicings-<Maker>` of `Oscairn Organ` beside the plugin file (in the folder
  that holds the `.clap`), each holding `<Name>.ovoicing` folders, in name
  order.

A document the reader refuses, or whose id an earlier one or the built-in
model has, is left out of a folder listing, and the reason goes to the host's
log (stderr without one). A host listing is not read until the model is
chosen; a refused one then leaves the loaded model in place. At most 64
models are listed, the built-in one included.

## Selecting

The Voicing page declares a host-drawn `item-picker` element (`id: "voicing"`,
`type: "org.oscairn.organ.voicing"`, `maxVersion: 1`, shown while the tonewheel
generator plays). Choosing a model is handled by the plugin's
`oscairn.item-choice/draft-1` extension (`set_item` / `get_item`, Oscairn
RFC 0052); there is no CLAP parameter, automation lane, MIDI control or scene
target for the voicing model.

When the host calls `set_item("voicing", "org.oscairn.organ.voicing", item, message, cap)`
on the main thread:

1. `item == NULL` selects the built-in `Oscairn` model (never refused). For a
   non-null `oscairn_item_t`, the plugin checks the picker id, item type,
   version, item id and reads and validates the document at `item.path`. Any
   problem is refused synchronously: nothing changes, a UTF-8 reason is written
   to `message`, and `set_item` returns `false`.
2. Out of Range, Robbing Depth, Percussion 1' Cancel, Percussion Drawbar Drop,
   Overdrive and Rotary Speaker are set to the model's values and take them as
   their defaults, and the host is asked to read the parameters' info and
   values again (`CLAP_PARAM_RESCAN_INFO | CLAP_PARAM_RESCAN_VALUES`).
3. If the plugin is active, an engine is prepared with the new voicing at the
   current sample rate and published through `VoicingSwap`. At the start of the
   next block the audio thread takes the prepared voicing into its engine
   (`VoicingSwap::take_into`, `Engine::take_voicing`): atomics only, no lock
   and no allocation, and asks for a main-thread callback so `on_main_thread`
   reclaims the retired engine. When inactive, the voicing is updated directly
   for the next `activate`. Held and releasing keys go on sounding at their
   phases, with the new model's levels from that sample. The level steps, as
   for a drawbar move; there is no glide. The stated bound, checked by
   `tests/model_switch.rs` on a held chord switched between the B-3 and
   setBfree models both ways: the step at the switch is no larger than the new
   model's own largest sample-to-sample step plus the largest difference
   between the two models' outputs. A wheel that changes between a sine and a
   table keeps its phase. A sampled click still sounding stops.
4. `clap_host_state.mark_dirty` is called and `set_item` returns `true`.
   `get_item("voicing", id, sha256)` copies the active item's id and SHA-256
   (65-byte NUL-terminated buffers) and returns `true`, or returns `false` when
   the built-in `Oscairn` model is active or the picker id is unknown.

## Compatibility of saved states

A state saves the parameters and the loaded model's id and SHA-256 (the hash
the host listed it with; empty when the host listed none). Loading it keeps
every value it saved, an edited one included: the model gives the defaults,
not the values. The model comes from the installed items in this order
(RFC 0052, "Which item a state gets"):

1. the built-in model, when the state names its id or its old one;
2. the first item with the saved id and hash;
3. the first item with the saved hash, whatever its id;
4. the first item with the saved id: it plays and the host's log says the
   model has changed since the state was saved;
5. none: the built-in model plays with the state's values, and the log says
   the model is not installed (for example, when its maker's package is not
   installed).

A state with no hash (version 8, saved by 0.1.x) or an item listed with none
matches by id alone.

`ORG1` state versions 1 to 9 load, with every parameter they lack at its
default (`src/state.rs`): version 1 lacks Percussion Source (id 16) and
everything after, version 2 lacks Key Click (17) and after, version 3 lacks
Generator Type (18) and Voicing (19), version 4 lacks Out of Range (20) and
after, version 5 lacks Robbing Depth (21) and after, version 6 lacks Percussion
1' Cancel (22) and after, version 7 lacks the model's id and plays the built-in
model, version 8 has the id and no hash, and version 9 adds the hash (versions
8 and 9 carry a reserved word for the retired parameter 24 slot, ignored on
load, and lack Overdrive, Rotary Speaker and Rotary Speed). Version 10 is the
current one. An unknown version, a bad magic or a bad id or hash (longer than
128 or 64 bytes, or not UTF-8) fails to load.

A document written before a member existed loads with that member at the
built-in model's value.
