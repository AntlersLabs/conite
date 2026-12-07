//! Process creation helpers shared by the supervisor, installers and runtime probes.

use std::process::Command;

/// Keep a console-subsystem child from attaching to a Windows console (often hosted by Windows
/// Terminal). Closing that window sends CTRL_CLOSE_EVENT, which terminates a database or web
/// server that the user only meant to hide. On other platforms this is a no-op.
pub(crate) fn hide_console(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}
