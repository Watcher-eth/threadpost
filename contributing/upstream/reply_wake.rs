//! Executable design for a single Desktop-owned reply subscription.
//! One instance per approved question. Only the authenticated event receiver
//! holds the signal end. The thread actor alone can start a turn.
use std::time::Instant;

#[derive(Debug, PartialEq, Eq)]
struct Binding {
    thread: u128,
    // Desktop-local handles, replaced on connection or account changes.
    connection: u128,
    channel: u128,
    question: u64,
}

struct Watch {
    bound: Binding,
    expires: Instant,
    pending: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Admission {
    Idle,
    Busy,
    Denied,
}

impl Watch {
    // Called only by the owner consent path, never by a tool or peer.
    fn approved(bound: Binding, expires: Instant) -> Self {
        Self {
            bound,
            expires,
            pending: None,
        }
    }

    // The local subscription supplies the binding. The event cannot select
    // a destination, inject instructions or grant itself authority.
    fn reply(&mut self, source: &Binding, event: u64, now: Instant) {
        if source == &self.bound && event > self.bound.question && now < self.expires {
            self.pending.get_or_insert(event);
        }
    }

    // Run on a matching event or a transition to idle, never on a timer.
    // The actor rechecks permission and takes the watch under the same lock
    // used for turn admission. Revocation drops the whole slot.
    fn take_ready(
        slot: &mut Option<Self>,
        current: &Binding,
        now: Instant,
        admission: Admission,
    ) -> Option<u64> {
        let watch = slot.as_ref()?;
        if now >= watch.expires || admission == Admission::Denied || &watch.bound != current {
            *slot = None;
            return None;
        }
        if admission == Admission::Busy {
            return None;
        }
        let event = watch.pending?;
        *slot = None;
        Some(event)
    }
}

fn binding() -> Binding {
    Binding {
        thread: 1,
        connection: 2,
        channel: 3,
        question: 4,
    }
}

#[test]
fn no_model_work_without_a_matching_reply() {
    let now = Instant::now();
    let mut slot = Some(Watch::approved(
        binding(),
        now + std::time::Duration::from_secs(30),
    ));
    for other in [
        Binding {
            thread: 6,
            ..binding()
        },
        Binding {
            connection: 6,
            ..binding()
        },
        Binding {
            channel: 6,
            ..binding()
        },
        Binding {
            question: 6,
            ..binding()
        },
    ] {
        slot.as_mut().unwrap().reply(&other, 9, now);
    }
    assert_eq!(
        Watch::take_ready(&mut slot, &binding(), now, Admission::Idle),
        None
    );
    slot.as_mut().unwrap().reply(&binding(), 9, now);
    slot.as_mut().unwrap().reply(&binding(), 10, now);
    assert_eq!(
        Watch::take_ready(&mut slot, &binding(), now, Admission::Busy),
        None
    );
    assert_eq!(
        Watch::take_ready(&mut slot, &binding(), now, Admission::Idle),
        Some(9)
    );
    assert_eq!(
        Watch::take_ready(&mut slot, &binding(), now, Admission::Idle),
        None
    );
}

#[test]
fn recheck_authority_after_delivery() {
    let now = Instant::now();
    let end = now + std::time::Duration::from_secs(30);
    for (current, at, admission) in [
        (binding(), end, Admission::Idle),
        (binding(), now, Admission::Denied),
        (
            Binding {
                connection: 99,
                ..binding()
            },
            now,
            Admission::Idle,
        ),
    ] {
        let mut slot = Some(Watch::approved(binding(), end));
        slot.as_mut().unwrap().reply(&binding(), 8, now);
        assert_eq!(Watch::take_ready(&mut slot, &current, at, admission), None);
        assert!(slot.is_none());
    }
}
