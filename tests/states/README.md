# Saved test states

Saved states of Oscairn Organ (plugin id `org.oscairn.organ`), one folder per published version,
each written by that version's own CLAP `state.save` implementation. `cargo test` (the CI test
step) loads every `.state` file under `tests/states/` through the plugin's CLAP entry points
(`tests/states.rs`): each must open cleanly (both with `Voicings/` installed and without),
round-trip through `state.save`, and render finite, non-silent audio. The packages repository's
state check (`oscairn-plugin-check --state-from`) can use the same files.

## Versions covered

- `0.1.0`: initial release (state format `ORG1` version 8: 25 parameters + voicing model id).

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
