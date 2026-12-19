//! Budget boundaries of `RepairLoop::run`, driven through the public API with a
//! pure in-memory probe and a counting rule. Nothing here touches a toolchain.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use xpile_agent::{Budget, Probe, RepairLoop, RepairOutcome, RepairRule, Symptom};

const BROKEN: &str = "broken";
const FIXED: &str = "fixed";

/// Matches only `FIXED`; reports a build error for anything else.
struct FixedProbe;

impl Probe for FixedProbe {
    fn evaluate(&self, candidate: &str) -> Result<(), Symptom> {
        if candidate == FIXED {
            Ok(())
        } else {
            Err(Symptom::BuildError {
                stderr: "error[E0308]: mismatched types".to_string(),
            })
        }
    }
}

/// Counts how often the loop consults it. It turns `BROKEN` into `FIXED` and
/// otherwise returns a candidate that still fails the probe.
struct CountingRule {
    calls: Arc<AtomicUsize>,
    fix_broken: bool,
}

impl RepairRule for CountingRule {
    fn name(&self) -> &'static str {
        "counting"
    }

    fn apply(&self, _symptom: &Symptom, candidate: &str) -> Option<String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fix_broken && candidate == BROKEN {
            Some(FIXED.to_string())
        } else {
            Some(format!("{candidate}!"))
        }
    }
}

fn budget(max_iterations: u32, max_wall_clock: Duration) -> Budget {
    Budget {
        max_iterations,
        max_tokens: 0,
        max_wall_clock,
    }
}

fn loop_with_counter(budget: Budget, fix_broken: bool) -> (RepairLoop, Arc<AtomicUsize>) {
    let calls = Arc::new(AtomicUsize::new(0));
    let rule = CountingRule {
        calls: Arc::clone(&calls),
        fix_broken,
    };
    (RepairLoop::new(budget, vec![Box::new(rule)]), calls)
}

#[test]
fn zero_iteration_budget_exhausts_without_consulting_a_rule() {
    let (repair, calls) = loop_with_counter(budget(0, Duration::from_secs(60)), true);
    let outcome = repair.run(&FixedProbe, BROKEN);
    match &outcome {
        RepairOutcome::Exhausted { iterations, last } => {
            assert_eq!(*iterations, 0);
            assert!(matches!(last, Symptom::BuildError { .. }));
        }
        other => panic!("expected Exhausted, got {other:?}"),
    }
    assert!(outcome.source().is_none(), "fail-closed: no source");
    assert_eq!(calls.load(Ordering::SeqCst), 0, "no rule may run");
}

#[test]
fn zero_iteration_budget_still_accepts_a_matching_candidate() {
    let (repair, calls) = loop_with_counter(budget(0, Duration::from_secs(60)), true);
    let outcome = repair.run(&FixedProbe, FIXED);
    match &outcome {
        RepairOutcome::AlreadyMatching { source } => assert_eq!(source, FIXED),
        other => panic!("expected AlreadyMatching, got {other:?}"),
    }
    assert!(outcome.is_match());
    assert_eq!(calls.load(Ordering::SeqCst), 0, "no rule may run");
}

#[test]
fn zero_wall_clock_budget_exhausts_without_consulting_a_rule() {
    let (repair, calls) = loop_with_counter(budget(8, Duration::ZERO), true);
    let outcome = repair.run(&FixedProbe, BROKEN);
    match &outcome {
        RepairOutcome::Exhausted { iterations, .. } => assert_eq!(*iterations, 0),
        other => panic!("expected Exhausted, got {other:?}"),
    }
    assert!(outcome.source().is_none(), "fail-closed: no source");
    assert_eq!(calls.load(Ordering::SeqCst), 0, "no rule may run");
}

#[test]
fn one_iteration_budget_applies_exactly_one_rule_then_repairs() {
    let (repair, calls) = loop_with_counter(budget(1, Duration::from_secs(60)), true);
    let outcome = repair.run(&FixedProbe, BROKEN);
    match outcome {
        RepairOutcome::Repaired { iterations, source } => {
            assert_eq!(iterations, 1);
            assert_eq!(source, FIXED);
        }
        other => panic!("expected Repaired, got {other:?}"),
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn exhausted_run_consults_the_rule_once_per_budgeted_iteration() {
    let (repair, calls) = loop_with_counter(budget(3, Duration::from_secs(60)), false);
    let outcome = repair.run(&FixedProbe, BROKEN);
    match &outcome {
        RepairOutcome::Exhausted { iterations, last } => {
            assert_eq!(*iterations, 3);
            assert!(matches!(last, Symptom::BuildError { .. }));
        }
        other => panic!("expected Exhausted, got {other:?}"),
    }
    assert!(outcome.source().is_none(), "fail-closed: no source");
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}
