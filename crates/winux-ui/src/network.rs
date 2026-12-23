//! The network: its symbol, and the list of wireless networks.

use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{button, column, container, image, operation, row, scrollable, text, text_input},
};
use winux_system::network::{Link, Network, Password, Request, Security, WifiNetwork};

use crate::{CROSS, action, hint, style, switch, symbol};

const PASSWORD: &str = "network-password";

#[derive(Debug, Clone)]
pub enum Message {
    /// Something for the system.
    Request(Request),
    /// A network was clicked, by name.
    Choose(String),
    /// The password was changed.
    Password(Password),
    Submit,
}

/// What the user has entered so far.
#[derive(Default)]
pub struct Form {
    /// The network whose details are open.
    selected: Option<String>,
    password: Password,
}

impl Form {
    /// Returns what to ask the system for, if anything.
    pub fn update(
        &mut self,
        view: &NetworkView,
        message: Message,
    ) -> (Option<Request>, Task<Message>) {
        match message {
            Message::Request(request) => return (Some(request), Task::none()),
            Message::Choose(name) => {
                if let Some(network) = view.find(&name) {
                    return self.choose(network);
                }
            }
            Message::Password(password) => self.password = password,
            Message::Submit => return (self.submit(), Task::none()),
        }
        (None, Task::none())
    }

    /// Opens or closes the details of a network, or connects if there is nothing to ask.
    fn choose(&mut self, network: &WifiNetwork) -> (Option<Request>, Task<Message>) {
        self.password = Password::default();
        let name = Some(network.name.clone());
        let was_open = std::mem::take(&mut self.selected) == name;
        if was_open {
            return (None, Task::none());
        }
        if network.link == Link::None && (network.known || network.security == Security::Open) {
            return (Some(Request::Connect(network.name.clone(), None)), Task::none());
        }
        self.selected = name;
        (None, operation::focus(PASSWORD))
    }

    /// What to do with the password that was typed.
    fn submit(&mut self) -> Option<Request> {
        if self.password.0.is_empty() {
            return None;
        }
        let password = std::mem::take(&mut self.password);
        self.selected.take().map(|name| Request::Connect(name, Some(password)))
    }

    /// Gives the keyboard back to the password. The field loses it when the list changes its order.
    fn reordered(&self) -> Task<Message> {
        if self.selected.is_some() { operation::focus(PASSWORD) } else { Task::none() }
    }

    /// Asks for the password again after a failure.
    fn failed(&mut self, name: &str) -> Task<Message> {
        // The user may be typing the password of another network by now.
        if self.selected.is_some() {
            return Task::none();
        }
        self.password = Password::default();
        self.selected = Some(name.into());
        operation::focus(PASSWORD)
    }
}

/// The networks and how they are drawn.
pub struct NetworkView {
    pub network: Network,
    /// By strength.
    waves: [image::Handle; 4],
    off: image::Handle,
    cable: image::Handle,
    lock: image::Handle,
}

impl NetworkView {
    pub fn new(network: Network) -> Self {
        let draw = |svg: String| symbol(&svg).expect("the built-in symbol is valid");
        Self {
            network,
            waves: [0, 1, 2, 3].map(|strength| draw(waves(strength, false))),
            off: draw(waves(0, true)),
            cable: draw(CABLE.into()),
            lock: draw(LOCK.into()),
        }
    }

    /// Shows a new state, and keeps what the user is typing usable.
    pub fn replace(&mut self, network: Network, form: Option<&mut Form>) -> Task<Message> {
        let old = std::mem::replace(&mut self.network, network);
        let failed = |network: &Network| network.wifi.as_ref()?.failed.clone();
        let Some(form) = form else { return Task::none() };
        match failed(&self.network) {
            Some(name) if failed(&old).as_ref() != Some(&name) => form.failed(&name),
            _ if !names(&old).eq(names(&self.network)) => form.reordered(),
            _ => Task::none(),
        }
    }

    fn find(&self, name: &str) -> Option<&WifiNetwork> {
        self.network.wifi.as_ref()?.networks.iter().find(|network| network.name == name)
    }

    fn failed(&self) -> Option<&str> {
        self.network.wifi.as_ref()?.failed.as_deref()
    }

    /// The way this computer is connected.
    pub fn symbol(&self) -> &image::Handle {
        if self.network.wired { &self.cable } else { self.wifi_symbol() }
    }

    pub fn wifi_symbol(&self) -> &image::Handle {
        match self.network.current() {
            Some(WifiNetwork { link: Link::Connected, strength, .. }) => self.wave(*strength),
            Some(_) => &self.waves[0],
            None => &self.off,
        }
    }

    fn wave(&self, strength: u8) -> &image::Handle {
        &self.waves[usize::from(strength).min(3)]
    }

    /// The switch and the list of networks.
    pub fn view<'a>(&'a self, form: &'a Form) -> Element<'a, Message> {
        let mut content = column![].spacing(8);
        if self.network.wired {
            let symbol = image(self.cable.clone()).width(20).height(20);
            let line = row![symbol, text("Connected by cable")].spacing(10);
            content = content.push(container(line.align_y(Alignment::Center)).padding(10));
        }
        let Some(wifi) = &self.network.wifi else {
            let note = (!self.network.wired).then_some("Not connected. There is no Wi-Fi adapter.");
            return content.push(note.map(hint)).into();
        };
        let title =
            switch("Wi-Fi", wifi.enabled, |enabled| Message::Request(Request::Enable(enabled)));
        content = content.push(title);
        if !wifi.enabled {
            return content.push(hint("Wi-Fi is off.")).into();
        }
        if wifi.networks.is_empty() {
            return content.push(hint("Looking for networks...")).into();
        }
        let networks = wifi.networks.iter().map(|network| self.view_network(network, form));
        let networks = column(networks).width(Length::Fill);
        content.push(scrollable(networks).height(Length::Fill)).into()
    }

    fn view_network<'a>(
        &'a self,
        network: &'a WifiNetwork,
        form: &'a Form,
    ) -> Element<'a, Message> {
        let usable = network.known || network.security != Security::Other;
        let failed = self.failed() == Some(&network.name);
        let state = match network.link {
            Link::Connected => "Connected",
            Link::Connecting => "Connecting...",
            Link::None if failed => "Could not connect. Is the password right?",
            Link::None if !usable => "Cannot be set up here",
            Link::None if network.known => "Saved",
            Link::None if network.security == Security::Open => "Open",
            Link::None => "Secured",
        };
        let name = text(&network.name).size(13).wrapping(text::Wrapping::None);
        let lock = (network.security != Security::Open)
            .then(|| image(self.lock.clone()).width(14).height(14));
        let line = row![
            image(self.wave(network.strength).clone()).width(20).height(20),
            container(column![name, text(state).size(11)]).width(Length::Fill).clip(true),
        ]
        .push(lock)
        .spacing(10)
        .align_y(Alignment::Center);
        let selected = form.selected.as_ref() == Some(&network.name);
        let line = button(container(line).center_y(Length::Fill))
            .padding(Padding::ZERO.horizontal(10.0))
            .width(Length::Fill)
            .height(46)
            .style(style::flat(selected || network.link != Link::None))
            .on_press_maybe(usable.then(|| Message::Choose(network.name.clone())));
        let details: Option<Element<'_, Message>> = selected.then(|| {
            if network.link != Link::None {
                return action("Disconnect", Some(Message::Request(Request::Disconnect)));
            }
            let field = text_input("Password", &form.password.0)
                .id(PASSWORD)
                .secure(true)
                .on_input(|text| Message::Password(Password(text)))
                .on_submit(Message::Submit)
                .padding(8)
                .style(style::field);
            let ready = !form.password.0.is_empty();
            let connect = action("Connect", ready.then_some(Message::Submit));
            row![field, connect].spacing(8).align_y(Alignment::Center).into()
        });
        let details = details.map(|details| {
            container(details).align_right(Length::Fill).padding(Padding::from([6, 10]))
        });
        column![line].push(details).into()
    }
}

/// In the order of the list.
fn names(network: &Network) -> impl Iterator<Item = &String> {
    network.wifi.iter().flat_map(|wifi| &wifi.networks).map(|network| &network.name)
}

fn waves(strength: usize, off: bool) -> String {
    let arcs = ["M23 42 Q32 33 41 42", "M14 32 Q32 15 50 32", "M5 22 Q32 -3 59 22"];
    let arcs = arcs.iter().enumerate().map(|(index, arc)| {
        let color = if index < strength { "#1b1b1b" } else { "#b4bac4" };
        format!(
            r##"<path d="{arc}" fill="none" stroke="{color}" stroke-width="5" stroke-linecap="round"/>"##
        )
    });
    let arcs: String = arcs.collect();
    let (dot, cross) = if off { ("#b4bac4", CROSS) } else { ("#1b1b1b", "") };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
{arcs}<circle cx="32" cy="52" r="5" fill="{dot}"/>{cross}</svg>"##
    )
}

const CABLE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<path d="M6 10 H58 V44 H6 Z M32 44 V54 M20 55 H44" fill="none" stroke="#1b1b1b" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/>
<path d="M22 20 H42 V34 H22 Z" fill="#1b1b1b"/></svg>"##;
const LOCK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
<rect x="12" y="28" width="40" height="30" rx="5" fill="#5f6670"/>
<path d="M20 28 V20 Q20 7 32 7 Q44 7 44 20 V28" fill="none" stroke="#5f6670" stroke-width="6"/></svg>"##;

#[cfg(test)]
mod tests {
    use super::*;

    fn network(known: bool, security: Security, link: Link) -> WifiNetwork {
        WifiNetwork { name: "a".into(), strength: 2, security, known, link }
    }

    fn form() -> Form {
        Form::default()
    }

    #[test]
    fn asks_only_for_what_is_needed() {
        for (known, security) in [(true, Security::Password), (false, Security::Open)] {
            let mut form = form();
            let (request, _) = form.choose(&network(known, security, Link::None));
            assert!(matches!(request, Some(Request::Connect(_, None))));
            assert_eq!(form.selected, None);
        }
        let mut form = form();
        let secured = network(false, Security::Password, Link::None);
        assert!(form.choose(&secured).0.is_none());
        assert!(form.submit().is_none(), "there is no password yet");
        assert_eq!(form.selected.as_deref(), Some("a"));
        form.password = Password("secret".into());
        assert!(matches!(form.submit(), Some(Request::Connect(_, Some(_)))));
        assert_eq!(form.password, Password::default());
    }

    #[test]
    fn a_failure_does_not_take_the_password_of_another_network() {
        let mut form = form();
        let _ = form.choose(&network(false, Security::Password, Link::None));
        form.password = Password("secret".into());
        let _ = form.failed("b");
        assert_eq!(form.selected.as_deref(), Some("a"));
        let mut form = Form::default();
        let _ = form.failed("b");
        assert_eq!(form.selected.as_deref(), Some("b"));
    }

    #[test]
    fn the_password_is_forgotten_when_another_network_is_chosen() {
        let mut form = form();
        let _ = form.choose(&network(false, Security::Password, Link::None));
        form.password = Password("secret".into());
        let other =
            WifiNetwork { name: "b".into(), ..network(false, Security::Password, Link::None) };
        let _ = form.choose(&other);
        assert_eq!(form.password, Password::default());
        // The second click on the same one closes its details.
        let _ = form.choose(&other);
        assert_eq!(form.selected, None);
    }

    #[test]
    fn the_symbols_can_be_drawn() {
        NetworkView::new(Network { wired: false, wifi: None });
    }
}
