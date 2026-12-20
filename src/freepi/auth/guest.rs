use crate::freepi::api::MeResponse;

/// Metadata returned to the interactive caller after the guest token is stored.
/// It intentionally has no `Debug` implementation because it carries a claim code.
pub(crate) struct GuestLoginResult {
    pub(crate) token: String,
    pub(crate) claim_code: Option<String>,
    pub(crate) github_bonus_credits: Option<u64>,
    pub(crate) first_task_treatment: bool,
}

/// FreePi guest status shown by the interactive caller after an online `/me`.
/// This function does not perform requests or decide when a prompt is shown.
pub(crate) fn guest_startup_note(me: &MeResponse) -> Option<&'static str> {
    me.guest.then_some(
        "You're using FreePi as a guest. Sign in anytime with /login free-pi for a daily allowance.",
    )
}

/// Whether the caller may offer a returning guest the sign-in choice.
/// `started_guest_this_run` prevents the extra prompt immediately after a new
/// guest trial was created; offline and non-terminal flows never prompt.
pub(crate) fn should_offer_guest_signin(
    me: &MeResponse,
    is_tty: bool,
    offline: bool,
    started_guest_this_run: bool,
) -> bool {
    me.guest && is_tty && !offline && !started_guest_this_run
}

/// Guest near-wall copy. The caller supplies the server's explicit experiment
/// treatment; the `/me` signal and account kind are checked here.
pub(crate) fn guest_near_wall_note(
    me: &MeResponse,
    handoff_treatment: bool,
) -> Option<&'static str> {
    (me.guest && handoff_treatment && me.raw["guest_near_wall"] == true).then_some(
        "A few guest requests left. Sign in with /login free-pi for a full daily allowance.",
    )
}

/// One-time first-run hints, for callers that already confirmed eligibility.
/// The boolean must reflect a top-level project check; this function does not
/// inspect the filesystem or infer experiment assignment.
pub(crate) fn first_task_hint(project: bool) -> &'static str {
    if project {
        "Try one of these on this project — just type it:\n  • Explain how this project is organized\n  • Find and fix one bug\n  • Add a test for the most important function"
    } else {
        "This folder doesn't look like a project. Typo works best on code you already have: quit, cd into a project, and run typo there. Or just type: Create a small runnable hello-world app here and run it."
    }
}

/// Format a one-time GitHub bonus for the terminal. Codes are displayed only
/// when they contain plain ASCII letters, digits, or hyphens and are bounded.
pub(crate) fn format_guest_bonus_box(claim_code: &str, credits: u64) -> Option<String> {
    if claim_code.is_empty()
        || claim_code.len() > 128
        || credits == 0
        || credits > i64::MAX as u64
        || !claim_code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return None;
    }
    let rows = [
        format!("GUEST BONUS  *  code {claim_code}"),
        format!(
            "Connect GitHub with /login free-pi  ->  +{} credits",
            crate::freepi::credits::format_number(credits as i64)
        ),
        "One time, on your first GitHub sign-in.".to_owned(),
    ];
    let inner = rows.iter().map(String::len).max()? + 4;
    let edge = format!("+{}+", "-".repeat(inner));
    let mut lines = vec![edge.clone()];
    lines.extend(
        rows.into_iter()
            .map(|line| format!("|  {line:<width$}|", width = inner - 2)),
    );
    lines.push(edge);
    Some(lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use crate::freepi::api::MeResponse;

    use super::{
        first_task_hint, format_guest_bonus_box, guest_near_wall_note, guest_startup_note,
        should_offer_guest_signin,
    };

    #[test]
    fn guest_startup_note_only_applies_to_a_guest_me_response() {
        let mut me = MeResponse::default();
        assert_eq!(guest_startup_note(&me), None);

        me.guest = true;
        assert!(guest_startup_note(&me).is_some_and(|line| line.contains("/login")));
    }

    #[test]
    fn near_wall_note_requires_guest_server_signal_and_treatment() {
        let mut me = MeResponse::default();
        me.guest = true;
        assert_eq!(guest_near_wall_note(&me, true), None);

        me.raw = json::object! { guest_near_wall: true };
        assert_eq!(guest_near_wall_note(&me, false), None);
        assert!(
            guest_near_wall_note(&me, true).is_some_and(|line| line.contains("/login free-pi"))
        );

        me.guest = false;
        assert_eq!(guest_near_wall_note(&me, true), None);
    }

    #[test]
    fn returning_guest_choice_is_only_for_online_tty_returning_guests() {
        let mut me = MeResponse::default();
        me.guest = true;
        assert!(should_offer_guest_signin(&me, true, false, false));
        assert!(!should_offer_guest_signin(&me, false, false, false));
        assert!(!should_offer_guest_signin(&me, true, true, false));
        assert!(!should_offer_guest_signin(&me, true, false, true));

        me.guest = false;
        assert!(!should_offer_guest_signin(&me, true, false, false));
    }

    #[test]
    fn first_task_hints_are_plain_terminal_instructions() {
        let project = first_task_hint(true);
        assert!(project.contains("Explain how this project is organized"));
        assert!(project.contains("Find and fix one bug"));

        let empty = first_task_hint(false);
        assert!(empty.contains("doesn't look like a project"));
        assert!(empty.contains("hello-world"));
    }

    #[test]
    fn guest_bonus_displays_only_a_bounded_safe_code_with_positive_credits() {
        let box_text = format_guest_bonus_box("FPI-1234-ABCD", 5000).unwrap();
        assert!(box_text.contains("FPI-1234-ABCD"));
        assert!(box_text.contains("+5,000 credits"));
        assert_eq!(format_guest_bonus_box("bad\u{1b}[2J", 5000), None);
        assert_eq!(format_guest_bonus_box("FPI-1234", 0), None);
        assert_eq!(format_guest_bonus_box(&"A".repeat(129), 5000), None);
    }
}
