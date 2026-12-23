use futures_util::StreamExt;
use tokio::{sync::Mutex, time::timeout};
use zbus::{Message, MessageStream, Proxy, Variant};

use super::*;
use crate::testing::{Bus, States, beside};

struct Program<'a> {
    proxy: Proxy<'a>,
    signals: MessageStream,
}

impl Program<'_> {
    async fn notify(
        &self,
        replaces: u32,
        (title, body): (&str, &str),
        actions: &[&str],
        hints: HashMap<&str, Variant<'_>>,
    ) -> u32 {
        let body = ("Mail", replaces, "mail", title, body, actions, hints, -1);
        self.proxy.call("Notify", &body).await.unwrap()
    }

    /// The next signal for us.
    async fn signal(&mut self) -> Message {
        loop {
            let next = timeout(Duration::from_secs(5), self.signals.next()).await;
            let message = next.expect("a signal").unwrap().unwrap();
            if message.header().interface().is_some_and(|name| name.as_str() == NAME)
                && message.message_type() == zbus::message::Type::Signal
            {
                return message;
            }
        }
    }
}

async fn with_server(
    steps: impl AsyncFnOnce(&Bus, UnboundedSender<Request>, States<Event>, Program<'_>),
) {
    let bus = Bus::new();
    let connection = bus.connect().await;
    let (send, mut requests) = unbounded_channel();
    let requests = Mutex::new(&mut requests);
    let follow = async |report: &dyn Fn(Option<Event>)| {
        serve(&connection, *requests.lock().await, |event| report(Some(event))).await
    };
    beside(follow, async |states| {
        let other = bus.connect().await;
        let dbus = zbus::fdo::DBusProxy::new(&other).await.unwrap();
        while !dbus.name_has_owner(NAME.try_into().unwrap()).await.unwrap() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let rule = zbus::MatchRule::builder().interface(NAME).build().unwrap();
        let signals = MessageStream::for_match_rule(rule, &other, None).await.unwrap();
        let proxy = Proxy::new(&other, NAME, PATH, NAME).await.unwrap();
        steps(&bus, send, states, Program { proxy, signals }).await;
    })
    .await;
}

fn shown(event: &Event) -> Option<&Notification> {
    if let Event::Show(notification) = event { Some(notification) } else { None }
}

#[tokio::test]
async fn shows_replaces_and_answers() {
    with_server(async |_, send, mut states, mut program| {
        let actions = ["default", "Open", "reply", "Reply"];
        let hints = HashMap::from([("urgency", Variant::from(2_u8))]);
        let id = program.notify(0, ("Hello", "<b>You &amp; me</b>"), &actions, hints).await;
        let event = states.wait(|event| shown(event).is_some()).await;
        let first = shown(&event).unwrap();
        assert_eq!((first.id, &*first.title, &*first.body), (id, "Hello", "You & me"));
        assert_eq!(first.actions, [("reply".to_string(), "Reply".to_string())]);
        assert!(first.has_default && first.critical && !first.transient);
        assert_eq!(first.icon, Icon::Named("mail".into()));

        assert_eq!(program.notify(id, ("Again", ""), &[], HashMap::new()).await, id);
        states.wait(|event| shown(event).is_some_and(|it| it.title == "Again")).await;
        // Unknown ones are not replaced.
        let second = program.notify(77, ("New", ""), &[], HashMap::new()).await;
        assert!(second != id && second != 77);

        let token = Some("token".to_string());
        send.send(Request::Invoke { id, action: "reply".into(), token }).unwrap();
        let signal = program.signal().await;
        assert_eq!(signal.body().deserialize::<(u32, String)>().unwrap(), (id, "token".into()));
        let signal = program.signal().await;
        assert_eq!(signal.body().deserialize::<(u32, String)>().unwrap(), (id, "reply".into()));
        send.send(Request::Dismiss(id)).unwrap();
        // Only once, although both ended it.
        send.send(Request::Expire(id)).unwrap();
        let signal = program.signal().await;
        assert_eq!(signal.body().deserialize::<(u32, u32)>().unwrap(), (id, DISMISSED));

        program.proxy.call::<_, _, ()>("CloseNotification", &(second,)).await.unwrap();
        states.expect(Some(Event::Withdraw(second))).await;
        let signal = program.signal().await;
        assert_eq!(signal.body().deserialize::<(u32, u32)>().unwrap(), (second, WITHDRAWN));
    })
    .await;
}

#[tokio::test]
async fn leaves_the_service_of_another_desktop_alone() {
    let bus = Bus::new();
    let other = bus.connect().await;
    other.request_name(NAME).await.unwrap();
    let (_send, mut requests) = unbounded_channel();
    let ours = bus.connect().await;
    let end = serve(&ours, &mut requests, |_| panic!("nothing should arrive"));
    timeout(Duration::from_secs(5), end).await.expect("gives up").unwrap();
    let dbus = zbus::fdo::DBusProxy::new(&ours).await.unwrap();
    let owner = dbus.get_name_owner(NAME.try_into().unwrap()).await.unwrap();
    assert_eq!(owner.as_str(), other.unique_name().unwrap().as_str());
}

#[test]
fn markup_becomes_text() {
    assert_eq!(
        plain("a < b, <a href=\"x\">link</a> &lt;i&gt; & &amp;amp;"),
        "a < b, link <i> & &amp;"
    );
    assert_eq!(plain("<"), "<");
    assert_eq!(plain("é<br/>ü &unknown; <never ends"), "éü &unknown; <never ends");
    assert_eq!(cut("éüö", 2), "éü…");
    assert_eq!(cut("éüö", 3), "éüö");
}

#[test]
fn pictures_must_be_what_they_say() {
    let read = |width: i32, height: i32, stride: i32, alpha: bool, channels: i32, bytes: usize| {
        let data = (width, height, stride, alpha, 8, channels, vec![7_u8; bytes]);
        picture(Variant::from(data).try_into().unwrap())
    };
    let Some(Icon::Picture { width: 2, height: 2, pixels }) = read(2, 2, 8, false, 3, 14) else {
        panic!("a picture whose last line has no padding")
    };
    assert_eq!(pixels, [7, 7, 7, 255].repeat(4));
    assert!(read(2, 2, 8, true, 4, 16).is_some());
    for wrong in [
        read(2, 2, 8, false, 3, 13),
        read(2, 2, 5, false, 3, 100),
        read(2, 2, 8, true, 3, 100),
        read(-1, 2, 8, true, 4, 100),
        read(2, 0, 8, true, 4, 100),
        read(i32::MAX, i32::MAX, i32::MAX, true, 4, 100),
    ] {
        assert_eq!(wrong, None);
    }
}

#[tokio::test]
async fn odd_and_too_many_ones_do_no_harm() {
    with_server(async |_, _send, mut states, program| {
        let long = "x".repeat(300);
        let actions = [&*long, "Too long", "ok", "One\ntwo"];
        let hints = HashMap::from([("desktop-entry", Variant::from(&*long))]);
        program.notify(0, ("Two\nlines", &"<".repeat(1 << 20)), &actions, hints).await;
        let event = states.wait(|event| shown(event).is_some()).await;
        let first = shown(&event).unwrap();
        assert_eq!((&*first.title, first.body.chars().count()), ("Two lines", BODY + 1));
        assert_eq!(first.actions, [("ok".to_string(), "One two".to_string())]);
        assert_eq!(first.desktop_entry, None);

        let body = ("Mail", 0_u32, "", "a", "", [""; 0], HashMap::<&str, Variant<'_>>::new(), -1);
        let mut refused = 0;
        for _ in 0..3 * BURST {
            refused += usize::from(program.proxy.call::<_, _, u32>("Notify", &body).await.is_err());
        }
        assert!(refused > 0);
        tokio::time::sleep(Duration::from_secs(1)).await;
        program.notify(0, ("Later", ""), &[], HashMap::new()).await;
        states.wait(|event| shown(event).is_some_and(|it| it.title == "Later")).await;
    })
    .await;
}
