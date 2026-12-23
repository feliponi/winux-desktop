//! Switching windows from the keyboard. It works without the interface, which only shows the choice.

use winux_ipc::{Event, SwitcherWindow};
use winux_wm::{Switcher, WindowId};

use crate::state::Winux;

impl Winux {
    /// Starts choosing a window, or goes on to the next one.
    pub fn switch(&mut self, back: bool) {
        match &mut self.switcher {
            Some(switcher) => switcher.step(back),
            None => {
                self.dismiss_menu();
                self.switcher = Switcher::new(self.stack.by_use(), self.stack.focused());
            }
        }
        self.show_switcher();
    }

    /// Goes to the chosen window.
    pub fn finish_switch(&mut self) {
        if let Some(switcher) = self.switcher.take() {
            self.tell_interface(&Event::SwitcherClosed);
            self.activate_window(switcher.selected());
        }
    }

    pub fn cancel_switch(&mut self) {
        if self.switcher.take().is_some() {
            self.tell_interface(&Event::SwitcherClosed);
        }
    }

    /// Call when a window has closed.
    pub fn remove_from_switcher(&mut self, id: WindowId) {
        let Some(switcher) = self.switcher.take() else { return };
        self.switcher = switcher.without(id);
        match self.switcher {
            Some(_) => self.show_switcher(),
            None => self.tell_interface(&Event::SwitcherClosed),
        }
    }

    fn show_switcher(&mut self) {
        let Some(switcher) = &self.switcher else { return };
        let windows = switcher.windows().iter().filter_map(|id| self.windows.get(id));
        let windows = windows
            .map(|managed| SwitcherWindow {
                app_id: managed.app_id.clone(),
                title: managed.title(),
            })
            .collect();
        let selected = switcher.position();
        let output = self.active_display().output.name();
        self.tell_interface(&Event::Switcher { windows, selected, output });
    }

    pub fn tell_interface(&mut self, event: &Event) {
        if let Some(ipc) = &mut self.ipc {
            ipc.send(event);
        }
    }
}
