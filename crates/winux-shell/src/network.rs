//! The network symbol in the taskbar and the panel with the wireless networks.

use iced::{
    Alignment, Element, Length, Padding, Task,
    widget::{
        button, column, container, image, operation, row, scrollable, space, text, text_input,
        toggler,
    },
    window::Id,
};
use iced_exwlshell::reexport::{
    Anchor, KeyboardInteractivity, Layer, LayerSize, NewLayerShellSettings, OutputOption,
};
use winux_system::network::{Link, Network, Password, Request, Security, WifiNetwork};

use crate::{
    app::{Bar, Message},
    icons,
    layout::BAR,
    status, style,
};

pub const PASSWORD: &str = "network-password";
const SIZE: (f32, f32) = (340.0, 440.0);
const GAP: f32 = 12.0;

/// The panel while it is open.
pub struct NetworkMenu {
    pub id: Id,
    pub bar: Id,
    /// The network whose details are open.
    selected: Option<String>,
    password: Password,
}

impl NetworkMenu {
    pub fn new(bar: &Bar) -> Self {
        Self { id: Id::unique(), bar: bar.id, selected: None, password: Password::default() }
    }

    pub fn settings(&self, bar: &Bar) -> NewLayerShellSettings {
        let height = SIZE.1.min(bar.screen_height - BAR - 2.0 * GAP).max(200.0);
        NewLayerShellSettings {
            size: LayerSize::px(SIZE.0 as u32, height as u32),
            layer: Layer::Overlay,
            anchor: Anchor::Bottom | Anchor::Right,
            exclusive_zone: Some(0),
            margin: Some((0, GAP as i32, GAP as i32, 0)),
            // For the password. It closes when it loses the keyboard.
            keyboard_interactivity: KeyboardInteractivity::OnDemand,
            output_option: OutputOption::GlobalName(bar.screen),
            events_transparent: false,
            namespace: Some("winux-network".into()),
            blur_option: Default::default(),
        }
    }

    pub fn type_password(&mut self, password: Password) {
        self.password = password;
    }

    /// Opens or closes the details of a network, or connects if there is nothing to ask.
    pub fn choose(&mut self, network: &WifiNetwork) -> (Option<Request>, Task<Message>) {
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
    pub fn submit(&mut self) -> Option<Request> {
        if self.password.0.is_empty() {
            return None;
        }
        let password = std::mem::take(&mut self.password);
        self.selected.take().map(|name| Request::Connect(name, Some(password)))
    }

    /// Gives the keyboard back to the password. The field loses it when the list changes its order.
    pub fn reordered(&self) -> Task<Message> {
        if self.selected.is_some() { operation::focus(PASSWORD) } else { Task::none() }
    }

    /// Asks for the password again after a failure.
    pub fn failed(&mut self, name: &str) -> Task<Message> {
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
        let draw = |svg: String| icons::symbol(&svg).expect("the built-in symbol is valid");
        Self {
            network,
            waves: [0, 1, 2, 3].map(|strength| draw(waves(strength, false))),
            off: draw(waves(0, true)),
            cable: draw(CABLE.into()),
            lock: draw(LOCK.into()),
        }
    }

    pub fn find(&self, name: &str) -> Option<&WifiNetwork> {
        self.network.wifi.as_ref()?.networks.iter().find(|network| network.name == name)
    }

    /// Names in the order of the list.
    pub fn names(&self) -> Vec<String> {
        let networks = self.network.wifi.iter().flat_map(|wifi| &wifi.networks);
        networks.map(|network| network.name.clone()).collect()
    }

    pub fn failed(&self) -> Option<&str> {
        self.network.wifi.as_ref()?.failed.as_deref()
    }

    pub fn view(&self, bar: Id, open: bool) -> Element<'_, Message> {
        let symbol = if self.network.wired { &self.cable } else { self.wifi_symbol() };
        status::button(symbol, open).on_press(Message::NetworkMenu(bar)).into()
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

    pub fn view_menu<'a>(&'a self, menu: &'a NetworkMenu) -> Element<'a, Message> {
        let mut content = column![].spacing(8);
        if self.network.wired {
            let symbol = image(self.cable.clone()).width(20).height(20);
            let line = row![symbol, text("Connected by cable")].spacing(10);
            content = content.push(container(line.align_y(Alignment::Center)).padding(10));
        }
        let Some(wifi) = &self.network.wifi else {
            let note = (!self.network.wired).then_some("Not connected. There is no Wi-Fi adapter.");
            return panel(content.push(note.map(hint)));
        };
        let title =
            switch("Wi-Fi", wifi.enabled, |enabled| Message::Network(Request::Enable(enabled)));
        content = content.push(title);
        if !wifi.enabled {
            return panel(content.push(hint("Wi-Fi is off.")));
        }
        if wifi.networks.is_empty() {
            return panel(content.push(hint("Looking for networks...")));
        }
        let networks = wifi.networks.iter().map(|network| self.view_network(network, menu));
        let networks = column(networks).width(Length::Fill);
        panel(content.push(scrollable(networks).height(Length::Fill)))
    }

    fn view_network<'a>(
        &'a self,
        network: &'a WifiNetwork,
        menu: &'a NetworkMenu,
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
        let selected = menu.selected.as_ref() == Some(&network.name);
        let line = button(container(line).center_y(Length::Fill))
            .padding(Padding::ZERO.horizontal(10.0))
            .width(Length::Fill)
            .height(46)
            .style(style::flat(selected || network.link != Link::None))
            .on_press_maybe(usable.then(|| Message::ChooseNetwork(network.name.clone())));
        let details: Option<Element<'_, Message>> = selected.then(|| {
            if network.link != Link::None {
                return action("Disconnect", Some(Message::Network(Request::Disconnect)));
            }
            let field = text_input("Password", &menu.password.0)
                .id(PASSWORD)
                .secure(true)
                .on_input(|text| Message::Password(Password(text)))
                .on_submit(Message::SubmitPassword)
                .padding(8)
                .style(style::field);
            let ready = !menu.password.0.is_empty();
            let connect = action("Connect", ready.then_some(Message::SubmitPassword));
            row![field, connect].spacing(8).align_y(Alignment::Center).into()
        });
        let details = details.map(|details| {
            container(details).align_right(Length::Fill).padding(Padding::from([6, 10]))
        });
        column![line].push(details).into()
    }
}

fn panel<'a>(content: iced::widget::Column<'a, Message>) -> Element<'a, Message> {
    container(content)
        .padding(12)
        .style(style::menu)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

/// A title with a switch at the other end.
pub fn switch<'a>(
    title: &'a str,
    on: bool,
    message: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    let switch = toggler(on).on_toggle(message).style(style::switch);
    row![text(title).size(15), space().width(Length::Fill), switch]
        .align_y(Alignment::Center)
        .padding(Padding::ZERO.horizontal(10.0))
        .into()
}

pub fn hint<'a>(note: &'a str) -> Element<'a, Message> {
    container(text(note)).padding(10).into()
}

fn action<'a>(label: &'a str, message: Option<Message>) -> Element<'a, Message> {
    button(text(label))
        .padding(Padding::from([7, 14]))
        .style(style::action)
        .on_press_maybe(message)
        .into()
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
    let (dot, cross) = if off { ("#b4bac4", status::CROSS) } else { ("#1b1b1b", "") };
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

    fn menu() -> NetworkMenu {
        let (id, bar) = (Id::unique(), Id::unique());
        NetworkMenu { id, bar, selected: None, password: Password::default() }
    }

    #[test]
    fn asks_only_for_what_is_needed() {
        for (known, security) in [(true, Security::Password), (false, Security::Open)] {
            let mut menu = menu();
            let (request, _) = menu.choose(&network(known, security, Link::None));
            assert!(matches!(request, Some(Request::Connect(_, None))));
            assert_eq!(menu.selected, None);
        }
        let mut menu = menu();
        let secured = network(false, Security::Password, Link::None);
        assert!(menu.choose(&secured).0.is_none());
        assert!(menu.submit().is_none(), "there is no password yet");
        assert_eq!(menu.selected.as_deref(), Some("a"));
        menu.type_password(Password("secret".into()));
        assert!(matches!(menu.submit(), Some(Request::Connect(_, Some(_)))));
        assert_eq!(menu.password, Password::default());
    }

    #[test]
    fn the_password_is_forgotten_when_another_network_is_chosen() {
        let mut menu = menu();
        let _ = menu.choose(&network(false, Security::Password, Link::None));
        menu.type_password(Password("secret".into()));
        let other =
            WifiNetwork { name: "b".into(), ..network(false, Security::Password, Link::None) };
        let _ = menu.choose(&other);
        assert_eq!(menu.password, Password::default());
        // The second click on the same one closes its details.
        let _ = menu.choose(&other);
        assert_eq!(menu.selected, None);
    }

    #[test]
    fn the_symbols_can_be_drawn() {
        NetworkView::new(Network { wired: false, wifi: None });
    }
}
