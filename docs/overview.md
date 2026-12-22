# Oscairn Organ

Oscairn Organ (`org.oscairn.organ`) is a tonewheel and combo-transistor organ instrument featuring 91 continuously running tonewheels, nine drawbars, harmonic percussion, key click, and a scanner vibrato/chorus.

## What it does

Oscairn Organ delivers authentic electromechanical and vintage combo organ sounds for jazz, gospel, rock, blues, and pop:

- **Tonewheel organ** — classic nine-drawbar registrations from mellow jazz comping and gospel swells to screaming rock leads.
- **Combo transistor organs** — switchable transistor organ voicing inspired by classic 1960s combo organs (Vox Continental and Farfisa Compact styles).
- **Stage-ready pairing** — designed to feed directly into an overdrive and rotary speaker effect (such as `Oscairn Rotary` from `oscairn/effects`) for a complete console-and-cabinet rig.

## How it works

Rather than allocating independent oscillators per note, Oscairn Organ models the shared mechanical generator of a real tonewheel console:

1. **91-wheel tone generator** — ninety-one continuously running wheels driven by the classic twelve gear ratios (slightly off equal temperament, just like a physical tonewheel generator). Holding multiple keys that share a wheel keeps them naturally phase-locked.
2. **Nine drawbars & foldback** — nine footages (`16'`, `5 1/3'`, `8'`, `4'`, `2 2/3'`, `2'`, `1 3/5'`, `1 1/3'`, `1'`) stepped from 0 to 8, with authentic octave foldback at the top of the manual and configurable behavior (extend or fold) outside the 61-key C2–C7 manual.
3. **Key click** — adjustable transient click on both key-on and key-off, scaled naturally by the active drawbars.
4. **Harmonic percussion** — 2nd (`4'`) or 3rd (`2 2/3'`) harmonic percussion with fast/slow decay, soft/normal level, and single- or multi-trigger response (muting the `1'` drawbar when active, just like a classic console).
5. **Vibrato & chorus scanner** — 6.9 Hz delay-line scanner offering three vibrato depths (V1–V3) and three chorus blends (C1–C3) mixing the swept signal with the dry organ.

## Models & customization

Oscairn Organ ships with the built-in **Oscairn** voicing (`org.oscairn.organ.oscairn`), ready to play with no extra downloads.

Through RFC 0052 voicing packages (stored under `Items/org.oscairn.organ.voicing/`), you can install additional organ voicings — or author your own JSON voicing file — to customize per-wheel levels and leakage, key taper across the manual, custom single-cycle wheel waveforms, key-click character, combo organ filters, and out-of-range foldback behavior, and switch voicings seamlessly while notes are held.

## Further reading

- [Parameters reference](parameters.md) — drawbars, percussion, scanner vibrato/chorus, and voicing controls.
- [Models & voicings](models.md) — voicing file format, built-in model, and installing additional voicings.
- [Repository README](../README.md) — building from source and developer documentation.
