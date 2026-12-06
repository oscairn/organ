# Voicing models

A voicing model is the part of the organ's sound that belongs to an instrument
rather than to the engine: the per-wheel level and leakage, the per-key taper,
the wheel waveforms, the key clicks, the compartment crosstalk, the
transistor generator's tabs and filter, and the defaults of the parameters an
instrument sets (percussion 1' cancel, percussion drawbar drop, loudness
robbing, out of range). In the code it is the `Voicing` struct in
`src/voicing.rs`. The engine prepares it at `Engine::activate` (`src/dsp.rs`)
and takes a new one while keys sound with `Engine::take_voicing`.

The parameters are in [parameters.md](parameters.md). The rotary speaker is a
separate effect and is not covered here; see
[oscairn/effects](https://github.com/oscairn/effects).

## What a model is

A model is a **data file**, not compiled code: one JSON object of kind
`org.oscairn.organ/voicing`, format version 1, read by `src/model.rs`.
`docs/voicing.schema.json` is its schema. The organ ships five, in
`Voicings/` (below); they are packed as the asset library
`org.oscairn.organ.voicings` (see [Packaging](#packaging)).

The one model in the code is the **built-in** model, `Voicing::default()`,
id `org.oscairn.organ.default`, name `Default`: what the organ plays with no
file at all, and the value of every field a file leaves out.

The plugin lists the built-in model and every model file it finds
([Installing](#installing)); the Tonewheel Model parameter chooses one
([Selecting](#selecting)).

## The file format

```json
{
  "kind": "org.oscairn.organ/voicing",
  "version": 1,
  "id": "com.example.organ.bright",
  "name": "Bright"
}
```

That is a whole, valid model: the built-in model under another name. The
rules, which the reader (`src/model.rs`) and the schema both apply:

- The file is a JSON object of at most 1 MiB (`MAX_FILE_BYTES`).
- `kind` must be `org.oscairn.organ/voicing` and `version` must be 1; anything
  else is refused, naming what it found. A file for another plugin's model
  kind is never read as an organ voicing.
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
| `kind` | const | yes | `"org.oscairn.organ/voicing"` | What the file is. |
| `version` | const | yes | `1` | The format version. |
| `id` | string | yes | 1 to 128 characters: letters, digits, `.`, `-`, `_` | The model's identity, reverse-DNS style. Saved states name the model by it, so it must not change once a model is shared. |
| `name` | string | yes | 1 to 64 characters, no control characters | What the plugin shows for the model. |
| `notes` | string | no | 1 to 4096 characters | Free text for where the values come from. The engine does not read it. |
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

Each file states only what its sources give; everything else is the built-in
model's. The sources are in each file's `notes`. `src/tonegen.c` and
`src/tonegen.h` are setBfree's; the Hammond figures come from the Hammond
XK-2 and XK-5 manuals, and the Roland VTW figures from Roland VTW firmware
research. `tests/models.rs`
checks every number below against its source.

| File | Id | Name | Members it sets | Source |
| --- | --- | --- | --- | --- |
| (built in) | `org.oscairn.organ.default` | Default | none: every field's default above | Sine wheels, no leakage, a flat taper and a flat level are placeholders (TODO(historical) in `src/voicing.rs`): no sourced values were found. The three parameter defaults are sourced in the field table. |
| `Voicings/hammond-b3.json` | `org.oscairn.organ.hammond-b3` | Hammond B-3 | `key_taper`: setBfree's 8' bus column, -7 dB below key 17, -3.5 dB below 22, 0 dB below 37, +3.5 dB below 49, +7 dB from 49; `compartment_crosstalk` 0.01; `perc_cancel_1ft` true; `perc_normal_drawbar_drop_db` -3; `robbing_depth_db` -9 | Taper `src/tonegen.c:565-577`, its dB values `:132-137` (setBfree tapers per key and bus; the engine has one gain per key, so the 8' column is used); crosstalk `src/tonegen.c:311`; cancel and drop: Hammond XK-2 manual pp.31-32, which describes the original organs (`robbing-and-perc-cancel.md:34, 39`); robbing: no measurement of a B-3 exists, setBfree's table (`src/tonegen.c:1871-1916`) is the only figure (`robbing-and-perc-cancel.md:15, 21`). |
| `Voicings/hammond-c3.json` | `org.oscairn.organ.hammond-c3` | Hammond C-3 | the same as the B-3 | No source names a difference the engine can express; Hammond's manuals name them together (`robbing-and-perc-cancel.md:34`). |
| `Voicings/setbfree.json` | `org.oscairn.organ.setbfree` | setBfree | `perc_cancel_1ft` true, `perc_normal_drawbar_drop_db` 20 log10(0.60512) = -4.3631697, `robbing_depth_db` -9, `compartment_crosstalk` 0.01 | `percTriggerBus` `src/tonegen.c:279`, cancel `:1601-1617`; `percDrawbarNormalGain` `:297`, applied `:3589`; `KEYCOMPRESSION` `src/tonegen.h:223`, table `src/tonegen.c:1871-1916`; crosstalk `:311`. Click, wheel level, leakage, waveform and taper stay built in: setBfree's click is a burst length, not a level. |
| `Voicings/hammond-xk.json` | `org.oscairn.organ.hammond-xk` | Hammond XK/SK | `perc_cancel_1ft` true, `perc_normal_drawbar_drop_db` -3, `robbing_depth_db` 0 | Cancel `robbing-and-perc-cancel.md:34, 48`; Percussion Drawbar Level -3 dB or 0 dB, so -3 (`:39, 48`); no robbing found (`:25`); Leakage Level defaults to Off (`hammond-dsp-progress.md:808`). |
| `Voicings/roland-vtw.json` | `org.oscairn.organ.roland-vtw` | Roland VTW | `wheel_level`: the VK7Wheel set, 0.00 dB for wheels 1-12 and -4.15 dB for wheels 13-91; `drawbar_law`: the drawbar law D (0, 3, 6, 12, 21, 38, 63, 89, 127 of 127); `perc_cancel_1ft` false, `perc_normal_drawbar_drop_db` -5.36; `foldback_db_per_octave` -3.0103 | From Roland VTW firmware research: the VK7Wheel wave set's per-wheel record levels; the drawbar law D (0, 3, 6, 12, 21, 38, 63, 89, 127 of 127), which the file's `drawbar_law` sets; each foldback octave -3 dB, which the file's `foldback_db_per_octave` sets; the 1' bar is never switched, so there is no 1' cancel; with percussion normal the other bars drop by 20 log10(34/63) = -5.36 dB against percussion off at the initial percussion level (the high-wheel end of a per-wheel drop that reaches -7.7 dB at the low wheels). Percussion sounds on the 4' or 2 2/3' wheel, as the engine's. Not expressible in the format, so the built-in values stay for them (the file's `notes` lists them): the per-key-and-bar powers that sum per wheel, the per-wheel fineTune, the three leakage voices, the key click law, the per-wheel drop and the percussion envelope. The Roland wheel waveforms are not available, so the model uses the engine's own wheel waveforms (sine). |
| `ComboVoicing::vox_continental()` | (in every model) | | level 0.35, 1.0, 0.5, 0.25; pulse 0.5, 0.25, 0.5, 0.25; filter `FLUTE`; output 0.275 | In the style of a Vox Continental from public descriptions; a starting point, not a measurement. |
| `ComboVoicing::farfisa_compact()` | (in every model) | | level 0.8, 1.0, 0.9, 0.7; pulse 0.5 all; filter `STRINGS`; output 0.132 | In the style of a Farfisa Compact from public descriptions; a starting point, not a measurement. |

Roland VK/VR and Nord C2 models are still not shipped: the sources give nothing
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
  "kind": "org.oscairn.organ/voicing",
  "version": 1,
  "id": "com.example.organ.worked-example",
  "name": "Worked example",
  "notes": "Illustrative values only: quieter top wheels, a trace of leakage, a flat taper, two low wheels on a table.",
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

1. Copy a shipped file or the example above and give it your own `id` (a
   reverse-DNS name you control, such as `com.example.organ.mine`) and
   `name`. The id is how a saved state finds the model again, so keep it once
   the model is in use.
2. Change the members whose values you have a source for, and say where each
   comes from in `notes`, as the shipped files do. Leave out what you have no
   value for: it stays the built-in model's.
3. A table is in its native order: `wheel_level`, `leakage` and `wave` by
   wheel 1 to 91 (C1 to F#8), `key_taper` by key C2 to C7. Gains are linear
   multipliers, not dB.

## Validating

```sh
cargo run --release --bin voicing-check -- my-organ.json
```

prints `my-organ.json: ok, <id> "<name>"`, or `refused:` and what is wrong,
with the same reader the plugin uses, and exits non-zero when a file is
refused. Any JSON Schema 2020-12 validator can also check a file against
`docs/voicing.schema.json`; the reader is the reference (the schema cannot
say that a wheel is listed once in `wave`).

In this repository `cargo test --locked --release` (what CI runs) also reads
every file in `Voicings/` with the reader and the schema (`tests/models.rs`)
and checks the shipped numbers against their sources.

## Packaging

A model is installed as an [asset library](https://github.com/oscairn/oscairn/blob/main/docs/library-archive.md#asset-packages)
(RFC 0009): an asset package whose files are the models, under `Voicings/`
in the library's tree. The organ's own models are the library
`org.oscairn.organ.voicings`:

```sh
tools/voicings-package.sh ~/oscairn/publisher.key 1.0.0 org.oscairn.organ.voicings-1.0.0.olib
```

checks every file in `Voicings/` with `voicing-check`, then packs them with
the host's `oscairn-sign asset-package` (built with Oscairn; on the `PATH`, or
named by `OSCAIRN_SIGN`) under the plugin's license. Your own models are
packed the same way, as the library `org.oscairn.organ.user-voicings`, with
your own name, license and folder:

```sh
LICENSE_ID=CC0-1.0 LICENSE_FILE=my-voicings/LICENSE \
    tools/voicings-package.sh my.key 1.0.0 my-voicings.olib org.oscairn.organ.user-voicings "My organ voicings" my-voicings/
```

where `my-voicings/` holds the `.json` files (any other file in it is left
out). A device holds one version of a library at a time, so all of your own
models go in that one library.

The release builds the organ's own library too: `tools/release/voicings_package.py`
packs `Voicings/*.json` (after `voicing-check`) as an unsigned archive,
`oscairn-organ-voicings.olib`, a file of the plugin's GitHub release. The
release manifest names it (`assetPackage`) and lists it in
`dependencies.assets`, so installing the organ installs it; the release's
self-check opens the archive and checks it. Its version is `ASSET_PACKAGE_VERSION`
in `tools/release/release.conf`, not the plugin's: raise it whenever `Voicings/`
changes. The repository's import signs and publishes it with the plugin once
oscairn/packages accepts a same-run asset package.

## Installing

The organ looks for model files when an instance starts (`plugin_init`), so a
model installed while an instance is open shows up in instances made after
it. It reads every `.json` file in these folders, in this order, in file-name
order within each:

- **Under Oscairn** (a host with the `oscairn.assets` extension, draft 2 or
  later): the `Voicings` folder of the asset library
  `org.oscairn.organ.voicings` (the organ's own, version 1.0.0 or later) and of
  `org.oscairn.organ.user-voicings` (yours), each when it is installed. Install
  a package made with `tools/voicings-package.sh` from the Library (Install...,
  File), like any asset package.
- **Under any other CLAP host:** the folder `Oscairn Organ/Voicings` beside the
  plugin file (in the folder that holds the `.clap`). Copy the `.json` files
  there.

A file the reader refuses, or whose id an earlier file or the built-in model
already has, is left out, and the reason goes to the host's log (stderr
without one). At most 64 models are listed, the built-in one included.

## Selecting

The **Tonewheel Model** parameter (id 24, on the Voicing page while the
tonewheel generator plays) lists the built-in model, `Default`, then the
models found. Choosing one:

1. Where the value arrives (`process` on the audio thread, or `flush`) only
   the request is recorded, and the host is asked for a main-thread callback.
2. On the main thread the file is read and checked again (a file changed into
   something bad since it was listed is refused, logged, and the parameter goes
   back to the model that is loaded), and an engine is prepared with it at the
   current sample rate.
3. Out of Range, Robbing Depth, Percussion 1' Cancel and Percussion Drawbar
   Drop are set to the model's values and take them as their defaults, and the
   host is asked to read the parameters' info and values again
   (`CLAP_PARAM_RESCAN_INFO | CLAP_PARAM_RESCAN_VALUES`).
4. At the start of the next block the audio thread takes the prepared voicing
   into its engine (`VoicingSwap`, `Engine::take_voicing`): atomics only, no
   lock and no allocation. Held and releasing keys go on sounding at their
   phases, with the new model's levels from that sample. The level steps, as
   for a drawbar move; there is no glide. The stated bound, checked by
   `tests/model_switch.rs` on a held chord switched between the B-3 and
   setBfree models both ways: the step at the switch is no larger than the new
   model's own largest sample-to-sample step plus the largest difference
   between the two models' outputs. A wheel that changes between a sine and a
   table keeps its phase. A sampled click still sounding stops.

The parameter's value is an index into this instance's list, which depends on
what is installed; automation of it is only meaningful on the same install.
Saved states store the model's id instead (below).

## Compatibility of saved states

A state saves the parameters and the loaded model's id. Loading it keeps
every value it saved, an edited one included: the model gives the defaults,
not the values. A state naming a model this device does not have plays the
built-in model with the state's values, and the host's log says which model
was missing.

`ORG1` state versions 1 to 7 load, with every parameter they lack at its
default (`src/state.rs`): version 1 lacks Percussion Source (id 16) and
everything after, version 2 lacks Key Click (17) and after, version 3 lacks
Generator Type (18) and Voicing (19), version 4 lacks Out of Range (20) and
after, version 5 lacks Robbing Depth (21) and after, version 6 lacks Percussion
1' Cancel (22) and after, and version 7 lacks Tonewheel Model (24) and the
model's id, so it plays the built-in model. Version 8 is the current one. An
unknown version, a bad magic or a bad id (longer than 128 bytes, or not UTF-8)
fails to load.

A model file written before a member existed loads with that member at the
built-in model's value.
