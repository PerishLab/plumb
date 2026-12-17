use super::super::{Completed, Failure, failure::check};
use super::Fixture;
use std::time::Duration;

fn worker(index: usize) -> Option<Completed> {
    Some(Completed {
        index,
        queued: Duration::ZERO,
        elapsed: Duration::ZERO,
        threads: 1,
        result: Err(Failure::Worker(
            "test program failed with exit status: 42\n/private/path TOKEN=value".into(),
        )),
    })
}

#[test]
fn mixed() {
    let mut fixture = Fixture::new();
    fixture.add("first", "test");
    fixture.add("last", "test");
    fixture.add("middle", "test");
    let plan = fixture.plan().unwrap();
    let mut results = (0..4).map(worker).collect::<Vec<_>>();
    for result in results.iter_mut().flatten() {
        result.result = Ok(());
    }
    check(&plan.programs, &results).unwrap();
    results[2] = None;
    assert_eq!(
        check(&plan.programs, &results).unwrap_err(),
        "test programs not started: 1"
    );
    results[3] = worker(3);
    results[1] = worker(1);
    assert_eq!(
        check(&plan.programs, &results).unwrap_err(),
        "test programs failed: sample:first (status unavailable), sample:middle (status unavailable); test programs not started: 1"
    );
}

#[test]
fn bounded() {
    let mut fixture = Fixture::new();
    for index in 0..10 {
        fixture.add(&format!("case{index}"), "test");
    }
    let mut plan = fixture.plan().unwrap();
    plan.programs[0].name = "TOKEN=value".into();
    plan.programs[1].target.name = "/private/path".into();
    plan.programs[2].target.name = "x".repeat(129);
    plan.programs[3].target.name = "line\n@writer".into();
    let results = (0..11).map(worker).collect::<Vec<_>>();
    let message = check(&plan.programs, &results).unwrap_err();
    let names = (3..9)
        .map(|i| format!("sample:case{i} (status unavailable)"))
        .collect::<Vec<_>>();
    assert_eq!(
        message,
        format!(
            "test programs failed: {}; failed test programs omitted: 5",
            names.join(", ")
        )
    );
}
