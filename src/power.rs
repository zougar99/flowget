//! The three things FlowGet may do to the machine when the night's downloads
//! are finished: sleep it, shut it down, or lock the session.
//!
//! Prism does the same from its queue window (`PostActionBanner.tsx` plus the
//! `postAction` setting), and so does IDM from its "when done" box. The idea is
//! old and it is the one automation people actually use: forty gigabytes at
//! three in the morning should not leave the computer awake until breakfast.
//!
//! Only three calls are needed, and Windows has had all three since Windows
//! 2000, so there is no new dependency:
//!
//! * `SetSuspendState(FALSE, FALSE, FALSE)` — sleep (`PowrProf.dll`).
//! * `ExitWindowsEx(EWX_SHUTDOWN | EWX_FORCEIFHUNG, 0)` — shut down
//!   (`user32.dll`).
//! * `LockWorkStation()` — lock (`user32.dll`).
//!
//! The privileges of a normal user are enough for the three: no elevation and
//! no policy change is asked for. On the other systems the module does nothing
//! and says so, so the caller can tell the user instead of pretending.
#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

/// Puts the computer to sleep.
///
/// The three arguments are: do not ask every program for its consent, do not
/// force the suspend, do not disable wake events. A refused suspend (a program
/// with an open dialog, a policy) is reported back instead of being hidden.
pub fn sleep() -> bool {
    #[cfg(target_os = "windows")]
    {
        // SAFETY: three BOOLEAN arguments, no pointer involved.
        unsafe {
            #[link(name = "PowrProf")]
            extern "system" {
                fn SetSuspendState(
                    hibernate: i32,
                    force_critical: i32,
                    disable_wake_event: i32,
                ) -> i32;
            }
            return SetSuspendState(0, 0, 0) != 0;
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Shuts the computer down.
///
/// `EWX_FORCEIFHUNG` closes the programs that stopped answering, which is what
/// a machine that ran alone all night needs; a program that is still alive is
/// asked to close normally first, so an unsaved document is not thrown away.
pub fn shutdown() -> bool {
    #[cfg(target_os = "windows")]
    {
        const EWX_SHUTDOWN: u32 = 0x0000_0001;
        const EWX_FORCEIFHUNG: u32 = 0x0000_0010;
        // SAFETY: two plain arguments, no pointer involved.
        unsafe {
            #[link(name = "user32")]
            extern "system" {
                fn ExitWindowsEx(flags: u32, reason: u32) -> i32;
            }
            return ExitWindowsEx(EWX_SHUTDOWN | EWX_FORCEIFHUNG, 0) != 0;
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Locks the session (the lock screen, the user still logged in).
pub fn lock() -> bool {
    #[cfg(target_os = "windows")]
    {
        // SAFETY: no arguments.
        unsafe {
            #[link(name = "user32")]
            extern "system" {
                fn LockWorkStation() -> i32;
            }
            return LockWorkStation() != 0;
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// The sentence the post-action banner shows for the action that will run.
pub fn describe(action: crate::model::PostAction) -> &'static str {
    use crate::model::PostAction;
    match action {
        PostAction::Nothing => "Nothing happens when every download is finished.",
        PostAction::CloseApp => "FlowGet closes when every download is finished.",
        PostAction::Sleep => "The computer sleeps when every download is finished.",
        PostAction::Shutdown => "The computer shuts down when every download is finished.",
        PostAction::Lock => "The session locks when every download is finished.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PostAction;

    #[test]
    fn every_action_has_a_sentence() {
        for action in PostAction::ALL {
            assert!(!describe(action).is_empty());
            // The countdown line is empty only for "Nothing".
            let line = action.line(15);
            assert_eq!(line.is_empty(), action == PostAction::Nothing);
            if action != PostAction::Nothing {
                assert!(line.contains("15s"), "{line}");
            }
        }
    }

    #[test]
    fn the_three_calls_have_the_shape_the_app_uses() {
        // The calls are not made here (a test machine must not go to sleep):
        // this only proves the three functions exist with the signature the
        // post-action calls them through.
        let answers: [fn() -> bool; 3] = [sleep, shutdown, lock];
        // `for` already gives each entry as a `fn() -> bool` value: naming the
        // type here is what would fail, not the call.
        assert_eq!(answers.len(), 3, "three calls, one per action");
    }
}
