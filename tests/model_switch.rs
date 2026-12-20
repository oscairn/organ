//! A voicing model changes while keys sound (oscairn/organ#2): phases,
//! envelopes and keys carry over, and the switch adds no step beyond the
//! level change itself.
//!
//! The stated bound: the step between the last sample of the old model and
//! the first of the new is at most the new model's own largest step plus the
//! largest difference between the two models' outputs, both measured on
//! engines that played the same notes from the same start without a switch.
//! That is what an instantaneous level change gives, the same as a drawbar
//! move; there is no glide.

use std::path::Path;

use oscairn_organ::dsp::Engine;
use oscairn_organ::model;
use oscairn_organ::params::{Params, KEY_CLICK, VOLUME};
use oscairn_organ::voicing::{Voicing, Wave};

const RATE: f64 = 48000.0;
const BLOCK: usize = 128;
/// The switch happens after this many blocks (a quarter second).
const BEFORE: usize = 94;
const AFTER: usize = 40;

fn load(name: &str) -> Voicing<'static> {
    let (folder, item) = match name {
        "hammond-b3.json" => ("Models/hammond", "Hammond B-3"),
        "hammond-c3.json" => ("Models/hammond", "Hammond C-3"),
        "hammond-xk.json" => ("Models/hammond", "Hammond XK-SK"),
        _ => ("Voicings", "setBfree"),
    };
    model::read(&Path::new(folder).join(format!("{item}.ovoicing/voicing.json")))
        .unwrap()
        .voicing
}

fn params() -> Params {
    let p = Params::new();
    for d in 0..9 {
        p.set(d, 8);
    }
    p.set(VOLUME, 1_000_000);
    // No key click: its noise is not the same in two engines' outputs.
    p.set(KEY_CLICK, 0);
    p
}

/// A chord held from the start, with (`release`) one key released just before
/// the switch so a release is sounding through it. The output of `BEFORE +
/// AFTER` blocks; with `switch_to`, the engine takes that voicing after
/// `BEFORE` blocks.
fn play(from: &Voicing, switch_to: Option<&Voicing>, release: bool) -> Vec<f32> {
    let p = params();
    let mut e = Box::new(Engine::new());
    e.activate(RATE, from);
    for k in [36, 48, 55, 60, 64, 67, 72] {
        e.note_on(k, 1.0, 0);
    }
    let (mut l, mut r) = ([0.0f32; BLOCK], [0.0f32; BLOCK]);
    let mut out = Vec::new();
    for b in 0..BEFORE + AFTER {
        if release && b == BEFORE - 2 {
            e.note_off(72, 0);
        }
        if b == BEFORE {
            if let Some(to) = switch_to {
                let mut prepared = Box::new(Engine::new());
                prepared.activate(RATE, to);
                e.take_voicing(&mut prepared);
            }
        }
        e.render(&p, &mut l, &mut r);
        out.extend_from_slice(&l);
    }
    out
}

fn largest_step(x: &[f32]) -> f32 {
    x.windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

fn largest_difference(x: &[f32], y: &[f32]) -> f32 {
    x.iter()
        .zip(y)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max)
}

#[test]
fn switching_to_the_same_values_changes_nothing() {
    // Phases, envelopes, a release and the robbing gain all carry over: a
    // switch to a model with the same values is no switch, but for float
    // rounding (the switch sums the keys' gains afresh; a release had taken
    // one key's out of the running sum).
    let xk = load("hammond-xk.json");
    let d = largest_difference(
        &play(&xk, Some(&load("hammond-xk.json")), true),
        &play(&xk, None, true),
    );
    assert!(d < 1e-6, "{d}");
    // With compartment crosstalk, held keys only, it is bit for bit. (A note
    // event with the crosstalk on updates the sums without the partner mix
    // until the next rebuild, a separate engine bug, so a release would
    // differ here by that.)
    let b3 = load("hammond-b3.json");
    assert_eq!(
        play(&b3, Some(&load("hammond-c3.json")), false),
        play(&b3, None, false)
    );
}

#[test]
fn a_switch_mid_chord_steps_no_more_than_the_level_change() {
    for (from, to) in [
        ("hammond-b3.json", "setbfree.json"),
        ("setbfree.json", "hammond-b3.json"),
    ] {
        let (a, b) = (load(from), load(to));
        let switched = play(&a, Some(&b), false);
        let (only_a, only_b) = (play(&a, None, false), play(&b, None, false));
        let at = BEFORE * BLOCK;
        assert_eq!(
            &switched[..at],
            &only_a[..at],
            "{from}: the output before the switch changed"
        );
        let step = (switched[at] - switched[at - 1]).abs();
        let own = largest_step(&only_b[at - BLOCK..]);
        let difference = only_a[at - BLOCK..]
            .iter()
            .zip(&only_b[at - BLOCK..])
            .map(|(x, y)| (x - y).abs())
            .fold(0.0, f32::max);
        println!("{from} -> {to}: step {step:.5}, new model's largest step {own:.5}, largest difference {difference:.5}");
        assert!(
            step <= own + difference + 1e-6,
            "{from} -> {to}: step {step} > {own} + {difference}"
        );
        // After the switch it is the new model, at its own phase.
        let tail = BLOCK * 4;
        let err = switched[at + tail..]
            .iter()
            .zip(&only_b[at + tail..])
            .map(|(x, y)| (x - y).abs())
            .fold(0.0, f32::max);
        assert!(
            err < 1e-4,
            "{from} -> {to}: after the switch the output differs from {to}'s by {err}"
        );
    }
}

#[test]
fn a_wheel_that_changes_between_a_sine_and_a_table_keeps_its_phase() {
    // A table holding one cycle of a sine plays what the circle plays, so a
    // switch between the two keeps the output continuous: the step is no
    // larger than the signal's own.
    let mut table = Voicing::default();
    for wave in &mut table.wave[..60] {
        *wave = Wave::Cycle(
            (0..256)
                .map(|i| (2.0 * std::f32::consts::PI * i as f32 / 256.0).sin())
                .collect(),
        );
    }
    let sine = Voicing::default();
    for (from, to) in [(&sine, &table), (&table, &sine)] {
        let switched = play(from, Some(to), true);
        let at = BEFORE * BLOCK;
        let own = largest_step(&switched[at - BLOCK..at]);
        let step = (switched[at] - switched[at - 1]).abs();
        assert!(
            step <= own * 1.05,
            "step {step}, the signal's own largest {own}"
        );
        let near = switched[at..]
            .iter()
            .zip(&play(to, None, true)[at..])
            .map(|(x, y)| (x - y).abs())
            .fold(0.0, f32::max);
        assert!(
            near < 2e-3,
            "the switched output is {near} from the new model's"
        );
    }
}
