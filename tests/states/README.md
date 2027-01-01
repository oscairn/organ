# Saved test states

Saved states of Oscairn Organ (plugin id `org.oscairn.organ`), one folder per published version,
each written by that version's own CLAP `state.save` implementation. `cargo test` (the CI test
step) loads every `.state` file under `tests/states/` through the plugin's CLAP entry points
(`tests/states.rs`): each must open cleanly (both with the voicing items listed and without),
round-trip through `state.save`, and render finite, non-silent audio. The packages repository's
state check (`oscairn-plugin-check --state-from`) can use the same files.

## Versions covered

- `0.1.0`: initial release (state format `ORG1` version 8: 25 parameters + voicing model id).
- `0.1.2`: deterministic key-click RNG reset and layouts (identical state format `ORG1` version 8).
- `0.2.3`: voicings as library items (state format `ORG1` version 9: 25 parameters + voicing model id and hash).
- `0.2.4`: voicing type folder migrated to `Items/org.oscairn.organ.voicing` (identical state format `ORG1` version 9).
- `0.2.5`: B-3 scanner line-box depths and Nord Organ 3 voicing (identical state format `ORG1` version 9).
- `0.2.6`: 4 ms band-limited key click and quieter key-off click (identical state format `ORG1` version 9).
- `0.2.7`: tail unit, note-end, late-event, and NaN-velocity fixes (identical state format `ORG1` version 9).
- `0.2.8`: CLAP RT boundary hardening (identical state format `ORG1` version 9).
- `0.3.0`: busbar key-click, 6550 tube overdrive, and Leslie 122/147 realism overhaul (state format `ORG1` version 10: 28 parameters + voicing model id and hash).
- `0.3.1`: responsive OrganConsole widget and Desktop/FANTOM-07 layouts (identical state format `ORG1` version 10).
- `0.3.2`: RT/CLAP edge-case hardening, DSP state sync, and denormal guards (identical state format `ORG1` version 10).
- `0.3.3`: CLAP thread safety, reset/zero-frame events, state streams, and tail hardening (identical state format `ORG1` version 10).

## The files

- `default.state`: a fresh instance with nothing changed (built-in model, all default parameters).
- `jazz-perc.state`: `org.oscairn.organ.hammond-b3` voicing, drawbars `888000000`, 3rd-harmonic
  fast soft percussion, chorus C3 (`VIBRATO=6`), key click 4.
- `rock-drive.state`: `org.oscairn.organ.setbfree` voicing, full drawbars `888888888`, percussion
  off, chorus C1 (`VIBRATO=4`), key click 6, volume 0.9, out-of-range fold, robbing depth -6 dB.

## Regenerating 0.1.0 states

```sh
cargo test --test states generate_0_1_0_states -- --ignored
```

## Reading old states

A 0.1.0 state is state format version 8 (a model id, no hash). The current organ writes version 10 (28 parameters, id and hash)
and still reads versions 1 to 9: `tests/states.rs` loads each file here, checks the parameters survive a save, and
that what it saves loads and saves again unchanged. `org.oscairn.organ.setbfree` and `org.oscairn.organ.hammond-b3`
resolve by id; the model parameter is a list position, so it is not compared.
