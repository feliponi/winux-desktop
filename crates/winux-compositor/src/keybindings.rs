//! Keyboard shortcuts handled by the compositor.

use smithay::input::keyboard::{Keysym, ModifiersState};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    pub alt: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub logo: bool,
}

impl From<&ModifiersState> for Mods {
    fn from(state: &ModifiersState) -> Self {
        Self { alt: state.alt, shift: state.shift, ctrl: state.ctrl, logo: state.logo }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Close,
    ToggleMaximize,
    Minimize,
    Unminimize,
    FocusNext,
    Quit,
    ToggleStart,
    ToggleQuickSettings,
    /// Choose the next window, or the previous one.
    Switch {
        back: bool,
    },
    CancelSwitch,
    Brightness {
        up: bool,
    },
    Volume {
        up: bool,
    },
    Mute {
        microphone: bool,
    },
    /// Brings another text console, or the desktop there, to the front.
    Console(i32),
    /// Closes the open menu of a panel.
    CloseMenu,
    /// Keeps a key from applications.
    Nothing,
}

/// Ctrl+Alt+F1 to F12. Without a desktop around us nobody else sees to it. The keyboard layout gives these keys
/// a symbol of their own.
pub fn console_action(key: Keysym) -> Option<Action> {
    let number = key.raw().checked_sub(Keysym::XF86_Switch_VT_1.raw())? + 1;
    (number <= 12).then_some(Action::Console(number as i32))
}

/// Finds the action for a key, given as the symbol it has without modifiers.
///
/// The host desktop captures the Super key, so the nested compositor uses Alt instead, and
/// Alt+Shift for windows.
pub fn action_for(mods: Mods, key: Keysym) -> Option<Action> {
    if let Some(action) = device_action(key) {
        return Some(action);
    }
    if mods == (Mods { alt: true, ..Mods::default() }) {
        return match key {
            Keysym::s => Some(Action::ToggleStart),
            Keysym::a => Some(Action::ToggleQuickSettings),
            Keysym::q => Some(Action::Switch { back: false }),
            _ => None,
        };
    }
    if mods != (Mods { alt: true, shift: true, ctrl: false, logo: false }) {
        return None;
    }
    Some(match key {
        Keysym::q => Action::Close,
        Keysym::m => Action::ToggleMaximize,
        Keysym::n => Action::Minimize,
        Keysym::u => Action::Unminimize,
        Keysym::j => Action::FocusNext,
        Keysym::e => Action::Quit,
        _ => return None,
    })
}

/// Keys for the computer itself, whatever else is pressed.
fn device_action(key: Keysym) -> Option<Action> {
    Some(match key {
        Keysym::XF86_MonBrightnessUp => Action::Brightness { up: true },
        Keysym::XF86_MonBrightnessDown => Action::Brightness { up: false },
        Keysym::XF86_AudioRaiseVolume => Action::Volume { up: true },
        Keysym::XF86_AudioLowerVolume => Action::Volume { up: false },
        Keysym::XF86_AudioMute => Action::Mute { microphone: false },
        Keysym::XF86_AudioMicMute => Action::Mute { microphone: true },
        _ => return None,
    })
}

/// Like `action_for`, while the user chooses a window. It ends when Alt is released.
pub fn switcher_action(mods: Mods, key: Keysym) -> Option<Action> {
    Some(match key {
        // Applications have to know about these when it is over.
        _ if key.is_modifier_key() => return None,
        Keysym::q | Keysym::Tab => Action::Switch { back: mods.shift },
        Keysym::Right => Action::Switch { back: false },
        Keysym::Left => Action::Switch { back: true },
        Keysym::Escape => Action::CancelSwitch,
        _ => Action::Nothing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALT_SHIFT: Mods = Mods { alt: true, shift: true, ctrl: false, logo: false };
    const BINDINGS: [(Keysym, Action); 6] = [
        (Keysym::q, Action::Close),
        (Keysym::m, Action::ToggleMaximize),
        (Keysym::n, Action::Minimize),
        (Keysym::u, Action::Unminimize),
        (Keysym::j, Action::FocusNext),
        (Keysym::e, Action::Quit),
    ];

    #[test]
    fn alt_shift_keys_map_to_actions() {
        for (key, action) in BINDINGS {
            assert_eq!(action_for(ALT_SHIFT, key), Some(action), "{key:?}");
        }
    }

    #[test]
    fn other_modifier_combinations_reach_the_application() {
        for (key, _) in BINDINGS {
            for mods in [
                Mods { alt: false, ..ALT_SHIFT },
                Mods { ctrl: true, ..ALT_SHIFT },
                Mods { logo: true, ..ALT_SHIFT },
            ] {
                assert_eq!(action_for(mods, key), None, "{mods:?} {key:?}");
            }
        }
        for key in [Keysym::m, Keysym::n, Keysym::u, Keysym::j, Keysym::e] {
            assert_eq!(action_for(Mods { shift: false, ..ALT_SHIFT }, key), None, "{key:?}");
        }
        assert_eq!(action_for(ALT_SHIFT, Keysym::z), None);
        assert_eq!(action_for(ALT_SHIFT, Keysym::s), None);
        assert_eq!(action_for(Mods::default(), Keysym::s), None);
    }

    #[test]
    fn consoles_have_their_own_symbols() {
        assert_eq!(console_action(Keysym::XF86_Switch_VT_1), Some(Action::Console(1)));
        assert_eq!(console_action(Keysym::XF86_Switch_VT_12), Some(Action::Console(12)));
        assert_eq!(console_action(Keysym::F2), None);
        assert_eq!(console_action(Keysym::XF86_AudioMute), None);
    }

    #[test]
    fn alt_opens_menus() {
        let alt = Mods { alt: true, ..Mods::default() };
        assert_eq!(action_for(alt, Keysym::s), Some(Action::ToggleStart));
        assert_eq!(action_for(alt, Keysym::a), Some(Action::ToggleQuickSettings));
        assert_eq!(action_for(alt, Keysym::q), Some(Action::Switch { back: false }));
    }

    #[test]
    fn device_keys_work_with_any_modifiers() {
        for mods in [Mods::default(), ALT_SHIFT] {
            let action = action_for(mods, Keysym::XF86_MonBrightnessDown);
            assert_eq!(action, Some(Action::Brightness { up: false }));
            let action = action_for(mods, Keysym::XF86_AudioMute);
            assert_eq!(action, Some(Action::Mute { microphone: false }));
        }
    }

    #[test]
    fn shift_goes_back_instead_of_closing_while_switching() {
        assert_eq!(switcher_action(ALT_SHIFT, Keysym::q), Some(Action::Switch { back: true }));
        assert_eq!(switcher_action(ALT_SHIFT, Keysym::e), Some(Action::Nothing));
        assert_eq!(switcher_action(ALT_SHIFT, Keysym::Shift_L), None);
    }
}
