//! Receives the notifications of programs, as the service `org.freedesktop.Notifications`.

use std::{
    collections::{BTreeSet, HashMap},
    time::{Duration, Instant},
};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use zbus::{
    Connection, OwnedVariant, fdo::RequestNameFlags, interface, object_server::SignalEmitter,
};

const NAME: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
/// Longer texts are cut. Nobody reads them here, and they would be kept for a while.
const TITLE: usize = 200;
const BODY: usize = 1000;
const ACTIONS: usize = 6;
/// Longer paths and names of icons are ignored.
const PATH_LENGTH: usize = 4096;
/// More than this in one second are refused.
const BURST: usize = 50;
/// Larger pictures are ignored, in pixels per side.
const PICTURE: i32 = 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A new one, or a new text for the one with the same id.
    Show(Notification),
    /// The program took it back.
    Withdraw(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    pub id: u32,
    /// Name of the program.
    pub app: String,
    /// Name of its `.desktop` file, if it tells.
    pub desktop_entry: Option<String>,
    pub title: String,
    pub body: String,
    pub icon: Icon,
    /// Keys and labels of the buttons.
    pub actions: Vec<(String, String)>,
    /// A click on the notification itself does something.
    pub has_default: bool,
    /// Must not be missed.
    pub critical: bool,
    /// Is of no use later.
    pub transient: bool,
    /// Stays after one of its buttons was used.
    pub resident: bool,
    pub duration: Duration,
}

#[derive(Clone, PartialEq)]
pub enum Icon {
    None,
    /// The name of an icon, or a path.
    Named(String),
    /// Red, green, blue and opacity of each pixel.
    Picture {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
    },
}

impl std::fmt::Debug for Icon {
    fn fmt(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::None => formatter.write_str("None"),
            Self::Named(name) => write!(formatter, "Named({name:?})"),
            Self::Picture { width, height, .. } => write!(formatter, "Picture({width}x{height})"),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Request {
    /// The user chose an action. The token lets the program come to the front.
    Invoke { id: u32, action: String, token: Option<String> },
    /// The user closed it.
    Dismiss(u32),
    /// It is gone without the user having done anything.
    Expire(u32),
}

/// Runs until the bus is gone. Does nothing if another desktop receives the notifications.
pub async fn serve(
    bus: &Connection,
    requests: &mut UnboundedReceiver<Request>,
    report: impl Fn(Event),
) -> zbus::Result<()> {
    let (events, mut received) = unbounded_channel();
    let server = Server { events, last: 0, open: BTreeSet::new(), since: Instant::now(), count: 0 };
    bus.object_server().at(PATH, server).await?;
    let flags = RequestNameFlags::DO_NOT_QUEUE;
    if let Err(err) = bus.request_name_with_flags(NAME, flags).await {
        tracing::info!("another program receives the notifications: {err}");
        return Ok(());
    }
    let server = bus.object_server().interface::<_, Server>(PATH).await?;
    loop {
        let request = tokio::select! {
            event = received.recv() => match event {
                Some(event) => {
                    report(event);
                    continue;
                }
                None => return Ok(()),
            },
            request = requests.recv() => match request {
                Some(request) => request,
                None => return Ok(()),
            },
        };
        let emitter = server.signal_emitter();
        let (id, reason) = match request {
            Request::Invoke { id, action, token } => {
                if !server.get().await.open.contains(&id) {
                    continue;
                }
                if let Some(token) = token {
                    Server::activation_token(emitter, id, &token).await?;
                }
                Server::action_invoked(emitter, id, &action).await?;
                continue;
            }
            Request::Dismiss(id) => (id, DISMISSED),
            Request::Expire(id) => (id, EXPIRED),
        };
        if server.get_mut().await.open.remove(&id) {
            Server::notification_closed(emitter, id, reason).await?;
        }
    }
}

const EXPIRED: u32 = 1;
const DISMISSED: u32 = 2;
const WITHDRAWN: u32 = 3;

struct Server {
    events: UnboundedSender<Event>,
    last: u32,
    /// Those that programs may still change, and want to hear about.
    open: BTreeSet<u32>,
    /// How many came since when.
    since: Instant,
    count: usize,
}

#[interface(name = "org.freedesktop.Notifications")]
impl Server {
    fn get_capabilities(&self) -> Vec<&str> {
        vec!["actions", "body", "icon-static", "persistence"]
    }

    fn get_server_information(&self) -> (&str, &str, &str, &str) {
        ("Winux", "Winux", env!("CARGO_PKG_VERSION"), "1.2")
    }

    #[expect(clippy::too_many_arguments, reason = "the protocol wants them")]
    fn notify(
        &mut self,
        app: String,
        replaces: u32,
        icon: String,
        title: String,
        body: String,
        actions: Vec<String>,
        mut hints: HashMap<String, OwnedVariant>,
        expires: i32,
    ) -> zbus::fdo::Result<u32> {
        if self.since.elapsed() >= Duration::from_secs(1) {
            (self.since, self.count) = (Instant::now(), 0);
        }
        self.count += 1;
        if self.count > BURST {
            return Err(zbus::fdo::Error::LimitsExceeded("too many notifications".into()));
        }
        let id = if self.open.contains(&replaces) {
            replaces
        } else {
            // Zero is not allowed.
            self.last = self.last.checked_add(1).unwrap_or(1);
            self.last
        };
        self.open.insert(id);

        let (default, buttons): (Vec<_>, Vec<_>) = actions
            .chunks_exact(2)
            // A key means nothing if it is cut.
            .filter(|pair| pair[0].len() <= TITLE)
            .map(|pair| (pair[0].clone(), line(&pair[1])))
            .partition(|(key, _)| key == "default");
        let picture = ["image-data", "image_data", "icon_data"]
            .iter()
            .find_map(|name| hints.remove(*name))
            .and_then(picture);
        let text = |name| hints.get(name).and_then(|value| <&str>::try_from(value).ok());
        let flag = |name| hints.get(name).and_then(|value| bool::try_from(value).ok());
        let urgency = hints.get("urgency").and_then(|value| u8::try_from(value).ok());
        let named = text("image-path").or(text("image_path")).unwrap_or(&icon);
        let icon = match (picture, named) {
            (Some(picture), _) => picture,
            (None, name) if name.is_empty() || name.len() > PATH_LENGTH => Icon::None,
            (None, name) => Icon::Named(name.strip_prefix("file://").unwrap_or(name).into()),
        };
        let critical = urgency == Some(2);
        let notification = Notification {
            id,
            app: line(&app),
            desktop_entry: text("desktop-entry").filter(|name| name.len() <= TITLE).map(Into::into),
            title: line(&title),
            body: cut(&plain(&cut(&body, 4 * BODY)), BODY),
            icon,
            actions: buttons.into_iter().take(ACTIONS).collect(),
            has_default: !default.is_empty(),
            critical,
            transient: flag("transient").unwrap_or(false),
            resident: flag("resident").unwrap_or(false),
            duration: match expires {
                1.. => Duration::from_millis(expires.unsigned_abs().into())
                    .clamp(Duration::from_secs(2), Duration::from_secs(60)),
                _ => Duration::from_secs(6),
            },
        };
        let _ = self.events.send(Event::Show(notification));
        Ok(id)
    }

    async fn close_notification(
        &mut self,
        id: u32,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        if self.open.remove(&id) {
            let _ = self.events.send(Event::Withdraw(id));
            Self::notification_closed(&emitter, id, WITHDRAWN).await?;
        }
        Ok(())
    }

    #[zbus(signal)]
    async fn notification_closed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, action: &str)
    -> zbus::Result<()>;

    #[zbus(signal)]
    async fn activation_token(
        emitter: &SignalEmitter<'_>,
        id: u32,
        token: &str,
    ) -> zbus::Result<()>;
}

fn cut(text: &str, length: usize) -> String {
    match text.char_indices().nth(length) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.into(),
    }
}

/// For places with room for one line only.
fn line(text: &str) -> String {
    cut(text, TITLE).replace(char::is_control, " ")
}

/// Many programs send markup although we tell them that we do not want any.
fn plain(markup: &str) -> String {
    let mut text = String::with_capacity(markup.len());
    let mut rest = markup;
    while let Some(start) = rest.find(['<', '&']) {
        text.push_str(&rest[..start]);
        rest = &rest[start..];
        let is_tag = rest[1..].starts_with(|next: char| next == '/' || next.is_ascii_alphabetic());
        let skipped = if rest.starts_with('<') {
            is_tag.then(|| rest.find('>')).flatten().map(|end| (end + 1, ""))
        } else {
            [("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&"), ("&quot;", "\""), ("&apos;", "'")]
                .iter()
                .chain(&[("&#39;", "'"), ("&#x27;", "'"), ("&nbsp;", " ")])
                .find(|(name, _)| rest.starts_with(name))
                .map(|(name, meaning)| (name.len(), *meaning))
        };
        let (length, meaning) = skipped.unwrap_or((1, &rest[..1]));
        text.push_str(meaning);
        rest = &rest[length..];
    }
    text + rest
}

/// Reads the picture that a program sent, if what it says about it is true.
fn picture(value: OwnedVariant) -> Option<Icon> {
    type Data = (i32, i32, i32, bool, i32, i32, Vec<u8>);
    let (width, height, stride, alpha, bits, channels, data) = Data::try_from(value).ok()?;
    let fits = (1..=PICTURE).contains(&width) && (1..=PICTURE).contains(&height);
    if !fits || bits != 8 || channels != if alpha { 4 } else { 3 } || stride < width * channels {
        return None;
    }
    let (stride, channels) = (stride as usize, channels as usize);
    let used = width as usize * channels;
    // The last line may be shorter than the others.
    if data.len() < stride.checked_mul(height as usize - 1)?.checked_add(used)? {
        return None;
    }
    let lines = data.chunks(stride).take(height as usize);
    let pixels = lines.flat_map(|line| line[..used].chunks_exact(channels));
    let pixels = pixels
        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2], pixel.get(3).copied().unwrap_or(u8::MAX)]);
    let pixels = pixels.collect();
    Some(Icon::Picture { width: width as u32, height: height as u32, pixels })
}

#[cfg(test)]
mod tests;
