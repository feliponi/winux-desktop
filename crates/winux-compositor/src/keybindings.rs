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
}

/// Finds the action for a key, given as the symbol it has without modifiers.
///
/// The host desktop captures the Super key, so the nested compositor uses Alt instead, and
/// Alt+Shift for windows.
pub fn action_for(mods: Mods, key: Keysym) -> Option<Action> {
    if mods == (Mods { alt: true, ..Mods::default() }) {
        return (key == Keysym::s).then_some(Action::ToggleStart);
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
                Mods { shift: false, ..ALT_SHIFT },
                Mods { ctrl: true, ..ALT_SHIFT },
                Mods { logo: true, ..ALT_SHIFT },
            ] {
                assert_eq!(action_for(mods, key), None, "{mods:?} {key:?}");
            }
        }
        assert_eq!(action_for(ALT_SHIFT, Keysym::z), None);
        assert_eq!(action_for(ALT_SHIFT, Keysym::s), None);
        assert_eq!(action_for(Mods::default(), Keysym::s), None);
    }

    #[test]
    fn alt_s_opens_start() {
        let alt = Mods { alt: true, ..Mods::default() };
        assert_eq!(action_for(alt, Keysym::s), Some(Action::ToggleStart));
    }
}
