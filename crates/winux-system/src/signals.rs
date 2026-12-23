//! Collects the signals of a service while other things are going on.

use std::{
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use futures_util::StreamExt;
use tokio::{sync::Notify, task::JoinHandle, time::sleep};
use zbus::{Connection, MatchRule, Message, MessageStream};

/// Changes come in groups. Wait this long for the rest of one.
const GROUP: Duration = Duration::from_millis(100);

/// Tells that something changed, not each signal.
///
/// A task of its own reads them. Signals that nobody reads fill a queue, and then the connection
/// delivers nothing more, not even the answer that somebody is waiting for.
pub struct Signals<C> {
    shared: Arc<Shared<C>>,
    reader: JoinHandle<()>,
}

struct Shared<C> {
    state: Mutex<State<C>>,
    news: Notify,
}

struct State<C> {
    change: Option<C>,
    ended: bool,
}

impl<C> Shared<C> {
    fn state(&self) -> MutexGuard<'_, State<C>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<C: Ord + Send + 'static> Signals<C> {
    /// `kind` tells what a signal means, if it matters.
    pub async fn listen(
        bus: &Connection,
        rule: MatchRule<'_>,
        kind: fn(&Message) -> Option<C>,
    ) -> zbus::Result<Self> {
        let rule = rule.to_owned();
        let mut stream = MessageStream::for_match_rule(rule, bus, None).await?;
        let state = Mutex::new(State { change: None, ended: false });
        let shared = Arc::new(Shared { state, news: Notify::new() });
        let ours = shared.clone();
        let reader = tokio::spawn(async move {
            while let Some(message) = stream.next().await {
                if let Some(change) = message.ok().as_ref().and_then(kind) {
                    let mut state = ours.state();
                    state.change = state.change.take().max(Some(change));
                    drop(state);
                    ours.news.notify_one();
                }
            }
            ours.state().ended = true;
            ours.news.notify_one();
        });
        Ok(Self { shared, reader })
    }

    /// Waits for a group of changes and returns the greatest. `None` at the end of the connection.
    /// Nothing is lost if this is interrupted.
    pub async fn next(&mut self) -> Option<C> {
        loop {
            let (changed, ended) = {
                let state = self.shared.state();
                (state.change.is_some(), state.ended)
            };
            if changed {
                sleep(GROUP).await;
                return self.shared.state().change.take();
            }
            if ended {
                return None;
            }
            self.shared.news.notified().await;
        }
    }
}

impl<C> Drop for Signals<C> {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

#[cfg(test)]
mod tests {
    use tokio::time::timeout;
    use zbus::{Proxy, interface, message::Type, object_server::SignalEmitter};

    use super::*;
    use crate::testing::Bus;

    struct Chatty;

    #[interface(name = "org.winux.Chatty")]
    impl Chatty {
        async fn ask(&self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) -> u32 {
            for number in 0..500 {
                Self::said(&emitter, number).await.unwrap();
            }
            7
        }

        #[zbus(signal)]
        async fn said(emitter: &SignalEmitter<'_>, number: u32) -> zbus::Result<()>;
    }

    #[tokio::test]
    async fn an_answer_arrives_behind_many_signals() {
        let bus = Bus::new();
        let _chatty = bus.serve("org.winux.Chatty", "/a", Chatty).await;
        let connection = bus.connect().await;
        let rule = MatchRule::builder().msg_type(Type::Signal).interface("org.winux.Chatty");
        let kind = |message: &Message| message.body().deserialize::<u32>().ok();
        let mut signals = Signals::listen(&connection, rule.build().unwrap(), kind).await.unwrap();
        let chatty = Proxy::new(&connection, "org.winux.Chatty", "/a", "org.winux.Chatty");
        let chatty = chatty.await.unwrap();
        let answer = timeout(Duration::from_secs(10), chatty.call::<_, _, u32>("Ask", &()));
        assert_eq!(answer.await.expect("no answer").unwrap(), 7);
        assert_eq!(signals.next().await, Some(499));
        assert!(timeout(Duration::from_millis(200), signals.next()).await.is_err());
    }
}
