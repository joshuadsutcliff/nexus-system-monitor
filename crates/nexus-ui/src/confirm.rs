//! Confirm policy and refusal rules for real process actions (UX plan step 4c).
//! Pure logic, no egui types: unit-testable without a UI.

use nexus_automation::ProcessActionType;
use serde::{Deserialize, Serialize};

/// A process action that needs a confirm decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcAction {
    Quit,
    ForceQuit,
    Suspend,
    Resume,
    SetPriority,
    /// Any other signal from the Send Signal menu. The signal comes with the request.
    Signal,
    SetAffinity,
}

impl ProcAction {
    pub const fn action_type(self) -> ProcessActionType {
        match self {
            Self::Quit => ProcessActionType::Terminate,
            Self::ForceQuit => ProcessActionType::ForceKill,
            Self::Suspend => ProcessActionType::Suspend,
            Self::Resume => ProcessActionType::Resume,
            Self::SetPriority => ProcessActionType::SetPriority,
            Self::Signal => ProcessActionType::Signal,
            Self::SetAffinity => ProcessActionType::SetAffinity,
        }
    }

    /// Label for the confirm button and the status line.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Quit => "Quit",
            Self::ForceQuit => "Force Quit",
            Self::Suspend => "Suspend",
            Self::Resume => "Resume",
            Self::SetPriority => "Set Priority",
            Self::Signal => "Send Signal",
            Self::SetAffinity => "Set Affinity",
        }
    }

    /// One plain sentence on what the action does.
    pub const fn effect(self) -> &'static str {
        match self {
            Self::Quit => "Asks the process to quit (SIGTERM). Unsaved work can be lost.",
            Self::ForceQuit => "Ends the process at once (SIGKILL). Unsaved work is lost.",
            Self::Suspend => "Freezes the process (SIGSTOP) until you resume it.",
            Self::Resume => "Continues a suspended process (SIGCONT).",
            Self::SetPriority => "Changes the scheduling priority (nice value).",
            Self::Signal => "Sends the chosen signal to the process.",
            Self::SetAffinity => "Limits which CPUs the process may run on.",
        }
    }
}

/// "Do not ask again" choices, one flag per action. All off by default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConfirmSkips {
    pub quit: bool,
    pub force_quit: bool,
    pub suspend: bool,
    pub resume: bool,
    pub set_priority: bool,
}

impl ConfirmSkips {
    pub const fn skips(&self, a: ProcAction) -> bool {
        match a {
            ProcAction::Quit => self.quit,
            ProcAction::ForceQuit => self.force_quit,
            ProcAction::Suspend => self.suspend,
            ProcAction::Resume => self.resume,
            ProcAction::SetPriority => self.set_priority,
            // Signal and affinity always ask: there is no skip flag for them.
            ProcAction::Signal | ProcAction::SetAffinity => false,
        }
    }

    pub fn set(&mut self, a: ProcAction, value: bool) {
        match a {
            ProcAction::Quit => self.quit = value,
            ProcAction::ForceQuit => self.force_quit = value,
            ProcAction::Suspend => self.suspend = value,
            ProcAction::Resume => self.resume = value,
            ProcAction::SetPriority => self.set_priority = value,
            ProcAction::Signal | ProcAction::SetAffinity => {}
        }
    }

    pub fn any(&self) -> bool {
        *self != Self::default()
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// True when the confirm dialog offers "Do not ask again" for this action.
pub const fn can_skip(a: ProcAction) -> bool {
    !matches!(a, ProcAction::Signal | ProcAction::SetAffinity)
}

/// Lowest and highest nice value the priority dialog accepts.
pub const NICE_MIN: i32 = -20;
pub const NICE_MAX: i32 = 19;

/// Checks a nice value. Returns the value or a plain-language reason.
pub fn validate_nice(n: i32) -> Result<i32, String> {
    if (NICE_MIN..=NICE_MAX).contains(&n) {
        Ok(n)
    } else {
        Err(format!("Nice value must be from {NICE_MIN} to {NICE_MAX}."))
    }
}

/// True when setting this nice value usually needs administrator rights.
pub const fn nice_needs_privileges(n: i32) -> bool {
    n < 0
}

/// True when the action must show the confirm dialog. Each action has its own flag:
/// skipping Quit never skips Force Quit.
pub const fn needs_confirm(skips: &ConfirmSkips, a: ProcAction) -> bool {
    !skips.skips(a)
}

/// Where a process action request came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionOrigin {
    /// A toolbar button, a context-menu pick, or a dialog OK.
    Pointer,
    /// A key press (Delete, Backspace). A stray key must never end a process.
    Keyboard,
    /// The Send Signal menu. It always asks, on every platform.
    SendSignal,
}

/// True when the confirm dialog must show for this request. Keyboard and Send Signal
/// requests ignore every "Do not ask again" flag; pointer requests honor them.
pub const fn must_confirm(skips: &ConfirmSkips, a: ProcAction, origin: ActionOrigin) -> bool {
    match origin {
        ActionOrigin::Keyboard | ActionOrigin::SendSignal => true,
        ActionOrigin::Pointer => needs_confirm(skips, a),
    }
}

/// Returns the refusal message for a target, or `None` when the action may go ahead.
/// `owner_uid` and `my_uid` are `None` when unknown; an unknown owner is not refused
/// (the OS error is shown if the action then fails).
pub fn refusal(
    pid: i32,
    name: &str,
    self_pid: u32,
    owner_uid: Option<u32>,
    my_uid: Option<u32>,
) -> Option<String> {
    if pid <= 1 {
        return Some(format!(
            "Refused: PID {pid} ({name}) is a system process and cannot be changed."
        ));
    }
    if u32::try_from(pid).is_ok_and(|p| p == self_pid) {
        return Some(format!(
            "Refused: PID {pid} is Nexus itself. Quit Nexus from its own menu."
        ));
    }
    if let (Some(owner), Some(me)) = (owner_uid, my_uid)
        && me != 0
        && owner != me
    {
        return Some(format!(
            "Refused: PID {pid} ({name}) belongs to another user (uid {owner}). You do not have permission."
        ));
    }
    None
}

/// Plain-language text for a failed action, with the OS error name.
pub fn describe_error(e: &nexus_automation::ActionError) -> String {
    use nexus_automation::ActionError as E;
    match e {
        E::TargetChanged { pid } => {
            format!("PID {pid} is no longer the same process. Nothing was sent.")
        }
        E::ValidationFailed { .. } => "the process no longer exists (ESRCH)".to_string(),
        E::ExecutionFailed { errno: 1, .. } => "operation not permitted (EPERM)".to_string(),
        E::ExecutionFailed { errno: 3, .. } => "the process no longer exists (ESRCH)".to_string(),
        other => other.to_string(),
    }
}

/// Owner uid of `pid` from `ps`, or `None` when unknown.
#[cfg(unix)]
pub fn os_uid_of(pid: u32) -> Option<u32> {
    let out = std::process::Command::new("ps")
        .args(["-o", "uid=", "-p", &pid.to_string()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout).trim().parse().ok()
}

#[cfg(not(unix))]
pub fn os_uid_of(_pid: u32) -> Option<u32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [ProcAction; 7] = [
        ProcAction::Quit,
        ProcAction::ForceQuit,
        ProcAction::Suspend,
        ProcAction::Resume,
        ProcAction::SetPriority,
        ProcAction::Signal,
        ProcAction::SetAffinity,
    ];

    #[test]
    fn keyboard_and_send_signal_ignore_skip_flags() {
        let all_skipped = ConfirmSkips {
            quit: true,
            force_quit: true,
            suspend: true,
            resume: true,
            set_priority: true,
        };
        for a in ALL {
            assert!(must_confirm(&all_skipped, a, ActionOrigin::Keyboard));
            assert!(must_confirm(&all_skipped, a, ActionOrigin::SendSignal));
        }
        assert!(!must_confirm(
            &all_skipped,
            ProcAction::Quit,
            ActionOrigin::Pointer
        ));
        assert!(must_confirm(
            &ConfirmSkips::default(),
            ProcAction::Quit,
            ActionOrigin::Pointer
        ));
    }

    #[test]
    fn every_action_asks_by_default() {
        let s = ConfirmSkips::default();
        for a in ALL {
            assert!(needs_confirm(&s, a), "{a:?} must ask by default");
        }
        assert!(!s.any());
    }

    #[test]
    fn skip_flags_are_independent_per_action() {
        let mut s = ConfirmSkips::default();
        s.set(ProcAction::Quit, true);
        assert!(!needs_confirm(&s, ProcAction::Quit));
        assert!(needs_confirm(&s, ProcAction::ForceQuit));
        s.set(ProcAction::ForceQuit, true);
        assert!(!needs_confirm(&s, ProcAction::ForceQuit));
        assert!(needs_confirm(&s, ProcAction::Suspend));
        s.reset();
        for a in ALL {
            assert!(needs_confirm(&s, a));
        }
    }

    #[test]
    fn refuses_pid_0_pid_1_and_self() {
        assert!(refusal(0, "kernel", 500, None, None).is_some());
        assert!(refusal(1, "launchd", 500, None, None).is_some());
        let me = refusal(500, "nexus", 500, None, None).unwrap();
        assert!(me.contains("Nexus itself"));
        assert!(refusal(501, "other", 500, Some(501), Some(501)).is_none());
    }

    #[test]
    fn refuses_other_users_unless_root_or_unknown() {
        let m = refusal(700, "daemon", 500, Some(0), Some(501)).unwrap();
        assert!(m.contains("another user"));
        assert!(refusal(700, "daemon", 500, Some(0), Some(0)).is_none());
        assert!(refusal(700, "x", 500, Some(0), None).is_none());
        assert!(refusal(700, "x", 500, None, Some(501)).is_none());
        assert!(refusal(700, "x", 500, Some(501), Some(501)).is_none());
    }

    #[test]
    fn signal_and_affinity_can_never_be_skipped() {
        let mut s = ConfirmSkips::default();
        s.set(ProcAction::Signal, true);
        s.set(ProcAction::SetAffinity, true);
        assert!(needs_confirm(&s, ProcAction::Signal));
        assert!(needs_confirm(&s, ProcAction::SetAffinity));
        assert!(!can_skip(ProcAction::Signal) && !can_skip(ProcAction::SetAffinity));
        assert!(can_skip(ProcAction::Quit));
    }

    #[test]
    fn nice_range_is_minus_20_to_19() {
        assert_eq!(validate_nice(-20), Ok(-20));
        assert_eq!(validate_nice(19), Ok(19));
        assert_eq!(validate_nice(0), Ok(0));
        assert!(validate_nice(-21).is_err());
        assert!(validate_nice(20).is_err());
        assert!(nice_needs_privileges(-1));
        assert!(!nice_needs_privileges(0));
    }

    #[test]
    fn maps_actions_to_signals() {
        assert_eq!(ProcAction::Quit.action_type(), ProcessActionType::Terminate);
        assert_eq!(
            ProcAction::ForceQuit.action_type(),
            ProcessActionType::ForceKill
        );
    }

    #[test]
    fn error_text_names_the_os_error() {
        use nexus_automation::ActionError as E;
        let e = E::ExecutionFailed {
            code: 3,
            errno: 1,
            tag: "action.signal.failed",
        };
        assert!(describe_error(&e).contains("EPERM"));
    }
}
