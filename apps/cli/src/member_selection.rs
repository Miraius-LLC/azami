//! Resolve explicit Member intent without ever selecting Operator credentials.
use azami_client::DiscoveredMemberSeat;
use thiserror::Error;

use crate::MemberArgs;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum SelectionError {
    #[error("No active Member seat matches the supplied selectors.")]
    NoMatch,
    #[error(
        "More than one active Member seat matches; supply --team or use the intended seated pane."
    )]
    Ambiguous,
}

impl SelectionError {
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::NoMatch => "member_selection_no_match",
            Self::Ambiguous => "member_selection_ambiguous",
        }
    }
}

/// Fully explicit selectors retain normal credential verification. Omitted
/// selectors are filled only from one matching verified seat. Never select
/// the first item in an ambiguous discovery response.
///
/// # Errors
/// Returns a typed selection failure before any command is dispatched.
pub fn resolve(
    requested: &MemberArgs,
    seats: &[DiscoveredMemberSeat],
) -> Result<MemberArgs, SelectionError> {
    if !requested.run.is_empty() && !requested.as_member.is_empty() {
        return Ok(requested.clone());
    }
    let mut matches = seats.iter().filter(|seat| {
        (requested.run.is_empty() || requested.run == seat.run_id)
            && (requested.as_member.is_empty() || requested.as_member == seat.member_id)
    });
    let seat = matches.next().ok_or(SelectionError::NoMatch)?;
    if matches.next().is_some() {
        return Err(SelectionError::Ambiguous);
    }
    Ok(MemberArgs {
        run: seat.run_id.clone(),
        as_member: seat.member_id.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn requested(run: &str, member: &str) -> MemberArgs {
        MemberArgs {
            run: run.into(),
            as_member: member.into(),
        }
    }
    fn seats() -> Vec<DiscoveredMemberSeat> {
        vec![
            DiscoveredMemberSeat {
                run_id: "run:a".into(),
                member_id: "lead".into(),
                role: "coordinator".into(),
                ..Default::default()
            },
            DiscoveredMemberSeat {
                run_id: "run:b".into(),
                member_id: "lead".into(),
                role: "coordinator".into(),
                ..Default::default()
            },
        ]
    }
    #[test]
    fn omission_and_partial_selection_require_one_matching_seat() {
        let seats = seats();
        assert!(matches!(
            resolve(&requested("", ""), &[]),
            Err(SelectionError::NoMatch)
        ));
        assert!(matches!(
            resolve(&requested("", ""), &seats),
            Err(SelectionError::Ambiguous)
        ));
        assert!(matches!(
            resolve(&requested("", "lead"), &seats),
            Err(SelectionError::Ambiguous)
        ));
        assert!(matches!(
            resolve(&requested("run:missing", ""), &seats),
            Err(SelectionError::NoMatch)
        ));
        assert_eq!(
            resolve(&requested("run:b", ""), &seats).unwrap().run,
            "run:b"
        );
        assert_eq!(
            resolve(&requested("", ""), &seats[..1]).unwrap().as_member,
            "lead"
        );
    }
    #[test]
    fn explicit_selection_retains_normal_verification_including_multiple_seats() {
        let result = resolve(&requested("run:b", "lead"), &seats()).unwrap();
        assert_eq!(result.run, "run:b");
        assert_eq!(
            resolve(&requested("run:other", "other"), &[])
                .unwrap()
                .as_member,
            "other"
        );
    }
}
