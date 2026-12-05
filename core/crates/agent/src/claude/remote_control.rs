//! The text the core types into the terminal for Remote Control (`adapter.md` section 5.9).
//!
//! The adapter only provides the bytes; the core writes them to the pseudo-terminal.

use super::argv::single_line;

/// `/remote-control <name>` then Enter: turns Remote Control on in a running session.
/// Control characters in `name` become spaces, so the name cannot end the line early or
/// inject keystrokes.
pub fn remote_control_connect_input(name: &str) -> Vec<u8> {
    format!("/remote-control {}\r", single_line(name).trim()).into_bytes()
}

/// `/remote-control` then Enter: opens the status panel of a connected session, from which
/// the user can disconnect.
pub fn remote_control_panel_input() -> Vec<u8> {
    b"/remote-control\r".to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connect_types_the_command_with_the_name_and_enter() {
        assert_eq!(
            remote_control_connect_input("Fix login · 3f9a1c2e"),
            "/remote-control Fix login · 3f9a1c2e\r".as_bytes()
        );
    }

    #[test]
    fn a_name_cannot_carry_extra_keystrokes() {
        let typed = remote_control_connect_input("a\r/exit\n\x1b[2Jb");
        assert_eq!(typed.iter().filter(|b| **b == b'\r').count(), 1);
        assert!(typed.ends_with(b"\r"));
        assert!(!typed.contains(&b'\n') && !typed.contains(&0x1b));
    }

    #[test]
    fn panel_is_the_bare_command_and_enter() {
        assert_eq!(remote_control_panel_input(), b"/remote-control\r");
    }
}
