//! Does Ruchy 5 accept what `xpile --target ruchy` writes? Today: no file.
//! No CI job runs the ignored tests; by hand:
//! `XPILE_RUCHY5=<ruchy> cargo test -p xpile --test ruchy5_accept -- --ignored --nocapture`

mod ruchy5_support;

use ruchy5_support::*;
use std::collections::BTreeSet;

#[test]
#[ignore = "NOT MEASURED: needs ruchy 5.20.0 in XPILE_RUCHY5"]
fn ruchy5_accepts_no_file_of_the_ruchy_target() {
    let ruchy = ruchy5();
    let judged = each_written("lane", |file| judge(&ruchy, file));
    let [as_written, changed] = accepted(&judged);
    let errors = BTreeSet::from_iter(judged.iter().filter_map(|j| j[1].as_ref().err()));
    println!("written: {}", judged.len());
    println!("accepted as written: {as_written}");
    println!("accepted after the header change: {changed}");
    println!("different first errors after the change: {}", errors.len());
    apply(Rule::NoneAccepted, &judged).unwrap();
}

#[test]
#[ignore = "NOT MEASURED: needs ruchy 5.20.0 in XPILE_RUCHY5"]
fn controls_of_the_real_program() {
    let ruchy = ruchy5();
    let dir = scratch("controls");
    let control = |name: &str, text: &str| {
        let file = dir.join(name).with_extension("ruchy");
        std::fs::write(&file, text).expect("write control");
        judge(&ruchy, &file)
    };
    let good = "def add (a b : Int) : Int := a + b\n";
    assert_eq!(control("good", good), [Ok(()), Ok(())]);
    let bad = control("bad", "def bad (a : Int) : Int := a +\n");
    assert!(bad[0].is_err() && bad[1].is_err(), "{bad:?}");
    let old = control("old", &format!("// header\n{good}"));
    assert!(old[0].is_err() && old[1].is_ok(), "{old:?}");
}

#[test]
fn rules_on_made_up_results() {
    use Rule::{AllAccepted, NoneAccepted};
    let v = |ok: bool| ok.then_some(()).ok_or_else(|| "no".to_string());
    let run = |a, b| [v(a), v(b)];
    let (no, yes) = (run(false, false), run(true, true));
    let (none, all) = ([no.clone(), no.clone()], [yes.clone(), yes.clone()]);
    assert_eq!(apply(NoneAccepted, &none), Ok(()));
    assert_eq!(apply(AllAccepted, &all), Ok(()));
    let (mixed, late) = ([yes, no.clone()], [no, run(false, true)]);
    for refused in [&all[..], &late, &mixed, &[]] {
        assert!(apply(NoneAccepted, refused).is_err());
    }
    for refused in [&none[..], &late, &mixed, &[]] {
        assert!(apply(AllAccepted, refused).is_err());
    }
}

#[test]
fn what_counts_as_refused_and_as_a_comment() {
    let refusal = verdict(Some(1), "a", "a:2:7: expected `def`\n");
    assert_eq!(refusal, Ok(Err("expected `def`".to_string())));
    assert_eq!(verdict(Some(0), "a", ""), Ok(Ok(())));
    for (code, stderr) in [(1, "a: No such file"), (1, ""), (2, "a:2:7: usage")] {
        assert!(verdict(Some(code), "a", stderr).is_err(), "{stderr}");
    }
    assert_eq!(dash_comments("//a\n //b\nx//c"), "--a\n --b\nx//c");
}

#[test]
fn at_least_700_files_are_written() {
    let written = each_written("count", |_| ()).len();
    assert!(written >= 700, "only {written} files written");
}
