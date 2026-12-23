//! Sound, through the protocol of PulseAudio, which PipeWire also speaks.

use std::{
    cell::{Cell, RefCell},
    io::{Read, Write},
    os::{fd::AsRawFd, unix::net::UnixStream},
    rc::Rc,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::{Duration, Instant},
};

use libpulse_binding::{
    callbacks::ListResult,
    context::{Context, FlagSet, State, subscribe::InterestMaskSet},
    mainloop::{
        api::Mainloop as _,
        events::io::FlagSet as IoFlagSet,
        standard::{IterateResult, Mainloop},
    },
    volume::{ChannelVolumes, Volume},
};

use crate::pause::Pause;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Output,
    Input,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// Identifies it.
    pub name: String,
    /// For people.
    pub label: String,
    pub percent: u8,
    pub muted: bool,
    /// Programs use this one unless told otherwise.
    pub chosen: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sound {
    pub outputs: Vec<Device>,
    pub inputs: Vec<Device>,
}

impl Sound {
    pub fn devices(&self, kind: Kind) -> &[Device] {
        match kind {
            Kind::Output => &self.outputs,
            Kind::Input => &self.inputs,
        }
    }

    pub fn chosen(&self, kind: Kind) -> Option<&Device> {
        self.devices(kind).iter().find(|device| device.chosen)
    }
}

/// All but the last are about the chosen device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    SetVolume(Kind, u8),
    ChangeVolume(Kind, i8),
    ToggleMute(Kind),
    Choose(Kind, String),
}

pub struct Requests {
    sender: Sender<Request>,
    /// A byte sent here ends the wait of the thread.
    wake: UnixStream,
}

impl Requests {
    pub fn send(&self, request: Request) {
        if self.sender.send(request).is_ok() {
            // If it is full, the thread is about to look anyway.
            let _ = (&self.wake).write(&[0]);
        }
    }
}

/// Follows the sound server on a thread of its own, which ends when the result is dropped.
/// `server` is the address, or `None` for the usual one.
pub fn start(
    server: Option<String>,
    report: impl Fn(Option<Sound>) + Send + 'static,
) -> std::io::Result<Requests> {
    let (sender, requests) = channel();
    let (wake, woken) = UnixStream::pair()?;
    wake.set_nonblocking(true)?;
    woken.set_nonblocking(true)?;
    let thread = thread::Builder::new().name("sound".into());
    thread.spawn(move || {
        let mut pause = Pause::default();
        let ended = Rc::new(Cell::new(false));
        while !ended.get() {
            let start = Instant::now();
            let connected = follow(server.as_deref(), &requests, &woken, &ended, &report);
            if ended.get() {
                return;
            }
            if connected {
                report(None);
            }
            let wait = pause.next(start.elapsed());
            tracing::debug!("no sound server, trying again in {wait:?}");
            wait_for_end(&woken, wait, &ended);
            // Nobody wants a volume from a minute ago.
            while requests.try_recv().is_ok() {}
        }
    })?;
    Ok(Requests { sender, wake })
}

fn wait_for_end(woken: &UnixStream, wait: Duration, ended: &Cell<bool>) {
    let end = Instant::now() + wait;
    let _ = woken.set_nonblocking(false);
    while let Some(left) = end.checked_duration_since(Instant::now()).filter(|left| !left.is_zero())
    {
        let _ = woken.set_read_timeout(Some(left));
        if matches!((&*woken).read(&mut [0; 64]), Ok(0)) {
            ended.set(true);
            break;
        }
    }
    let _ = woken.set_nonblocking(true);
}

/// Works with one connection until it fails. Returns whether it was ever ready.
fn follow(
    server: Option<&str>,
    requests: &Receiver<Request>,
    woken: &UnixStream,
    ended: &Rc<Cell<bool>>,
    report: &impl Fn(Option<Sound>),
) -> bool {
    let Some(mut mainloop) = Mainloop::new() else { return false };
    let Some(mut context) = Context::new(&mainloop, "Winux") else { return false };
    let Ok(reader) = woken.try_clone() else { return false };
    let has_ended = ended.clone();
    let on_wake = move |_, _, _| {
        if matches!((&reader).read(&mut [0; 64]), Ok(0)) {
            has_ended.set(true);
        }
    };
    let _wake = mainloop.new_io_event(woken.as_raw_fd(), IoFlagSet::INPUT, Box::new(on_wake));
    if let Err(err) = context.connect(server, FlagSet::NOAUTOSPAWN, None) {
        tracing::debug!("sound server: {err}");
        return false;
    }

    let mut client: Option<Client> = None;
    while !ended.get() {
        if !matches!(mainloop.iterate(true), IterateResult::Success(_)) {
            break;
        }
        match context.get_state() {
            State::Ready => {}
            State::Failed | State::Terminated => break,
            _ => continue,
        }
        let client = client.get_or_insert_with(|| Client::new(&mut context));
        for request in requests.try_iter() {
            client.handle(&mut context, request, report);
        }
        client.refresh(&context, report);
    }
    context.disconnect();
    client.is_some()
}

/// A device and what is needed to change its volume without losing the balance.
#[derive(Clone)]
struct Entry {
    device: Device,
    volume: ChannelVolumes,
}

/// Answers of the server to one round of questions.
#[derive(Default)]
struct Answers {
    outputs: Vec<Entry>,
    inputs: Vec<Entry>,
    default_output: String,
    default_input: String,
    missing: u8,
}

struct Client {
    outputs: Vec<Entry>,
    inputs: Vec<Entry>,
    /// Something changed since the last questions.
    outdated: Rc<Cell<bool>>,
    asked: Option<Rc<RefCell<Answers>>>,
    reported: Option<Sound>,
}

impl Client {
    fn new(context: &mut Context) -> Self {
        let outdated = Rc::new(Cell::new(true));
        let changed = outdated.clone();
        context.set_subscribe_callback(Some(Box::new(move |_, _, _| changed.set(true))));
        let interest = InterestMaskSet::SINK | InterestMaskSet::SOURCE | InterestMaskSet::SERVER;
        context.subscribe(interest, |_| {});
        Self { outputs: Vec::new(), inputs: Vec::new(), outdated, asked: None, reported: None }
    }

    fn devices(&mut self, kind: Kind) -> &mut Vec<Entry> {
        match kind {
            Kind::Output => &mut self.outputs,
            Kind::Input => &mut self.inputs,
        }
    }

    /// Asks for the current state if it changed, and takes in the answers when all are there.
    fn refresh(&mut self, context: &Context, report: &impl Fn(Option<Sound>)) {
        if let Some(asked) = self.asked.take_if(|asked| asked.borrow().missing == 0) {
            let mut answers = asked.take();
            for (list, default) in [
                (&mut answers.outputs, &answers.default_output),
                (&mut answers.inputs, &answers.default_input),
            ] {
                for entry in list {
                    entry.device.chosen = entry.device.name == *default;
                }
            }
            (self.outputs, self.inputs) = (answers.outputs, answers.inputs);
            self.report(report);
        }
        if self.asked.is_none() && self.outdated.take() {
            self.asked = Some(ask(context));
        }
    }

    fn handle(&mut self, context: &mut Context, request: Request, report: &impl Fn(Option<Sound>)) {
        let mut server = context.introspect();
        let (Request::SetVolume(kind, _)
        | Request::ChangeVolume(kind, _)
        | Request::ToggleMute(kind)
        | Request::Choose(kind, _)) = request;
        let devices = self.devices(kind);
        if let Request::Choose(_, name) = &request {
            if devices.iter().all(|entry| entry.device.name != *name) {
                return;
            }
            for entry in devices {
                entry.device.chosen = entry.device.name == *name;
            }
            match kind {
                Kind::Output => drop(context.set_default_sink(name, |_| {})),
                Kind::Input => drop(context.set_default_source(name, |_| {})),
            }
        } else {
            let Some(entry) = devices.iter_mut().find(|entry| entry.device.chosen) else { return };
            let old = entry.device.clone();
            let device = &mut entry.device;
            match request {
                Request::SetVolume(_, percent) => device.percent = percent.min(100),
                Request::ChangeVolume(_, by) => device.percent = changed(device.percent, by),
                Request::ToggleMute(_) => device.muted = !device.muted,
                Request::Choose(..) => unreachable!("handled above"),
            }
            // Whoever makes it louder wants to hear something.
            if device.percent > old.percent {
                device.muted = false;
            }
            let name = &device.name;
            if device.percent != old.percent {
                scale(&mut entry.volume, device.percent);
                let volume = &entry.volume;
                match kind {
                    Kind::Output => drop(server.set_sink_volume_by_name(name, volume, None)),
                    Kind::Input => drop(server.set_source_volume_by_name(name, volume, None)),
                }
            }
            if device.muted != old.muted {
                let muted = device.muted;
                match kind {
                    Kind::Output => drop(server.set_sink_mute_by_name(name, muted, None)),
                    Kind::Input => drop(server.set_source_mute_by_name(name, muted, None)),
                }
            }
        }
        // Answers to earlier questions do not know of this yet, and would undo it for a moment.
        self.asked = None;
        self.outdated.set(true);
        self.report(report);
    }

    fn report(&mut self, report: &impl Fn(Option<Sound>)) {
        let devices = |list: &[Entry]| list.iter().map(|entry| entry.device.clone()).collect();
        let sound = Sound { outputs: devices(&self.outputs), inputs: devices(&self.inputs) };
        if self.reported.as_ref() != Some(&sound) {
            self.reported = Some(sound.clone());
            report(Some(sound));
        }
    }
}

fn ask(context: &Context) -> Rc<RefCell<Answers>> {
    let answers = Rc::new(RefCell::new(Answers { missing: 3, ..Answers::default() }));
    let server = context.introspect();
    let to = answers.clone();
    server.get_server_info(move |info| {
        let mut to = to.borrow_mut();
        to.default_output = info.default_sink_name.as_deref().unwrap_or_default().into();
        to.default_input = info.default_source_name.as_deref().unwrap_or_default().into();
        to.missing -= 1;
    });
    let to = answers.clone();
    server.get_sink_info_list(move |result| match result {
        ListResult::Item(sink) => {
            let entry =
                entry(sink.name.as_deref(), sink.description.as_deref(), sink.volume, sink.mute);
            to.borrow_mut().outputs.extend(entry);
        }
        ListResult::End | ListResult::Error => to.borrow_mut().missing -= 1,
    });
    let to = answers.clone();
    server.get_source_info_list(move |result| match result {
        // Every output can also be recorded from. That is not a microphone.
        ListResult::Item(source) if source.monitor_of_sink.is_some() => {}
        ListResult::Item(source) => {
            let entry = entry(
                source.name.as_deref(),
                source.description.as_deref(),
                source.volume,
                source.mute,
            );
            to.borrow_mut().inputs.extend(entry);
        }
        ListResult::End | ListResult::Error => to.borrow_mut().missing -= 1,
    });
    answers
}

fn entry(
    name: Option<&str>,
    label: Option<&str>,
    volume: ChannelVolumes,
    muted: bool,
) -> Option<Entry> {
    let name = name?.to_string();
    let percent = f64::from(volume.max().0) * 100.0 / f64::from(Volume::NORMAL.0);
    let device = Device {
        label: label.unwrap_or(&name).into(),
        name,
        percent: percent.round() as u8,
        muted,
        chosen: false,
    };
    Some(Entry { device, volume })
}

/// Other programs may allow more than 100 percent. Leave that alone, but do not add to it.
fn changed(percent: u8, by: i8) -> u8 {
    percent.saturating_add_signed(by).min(percent.max(100))
}

/// Sets the loudest channel and keeps the others in proportion.
fn scale(volume: &mut ChannelVolumes, percent: u8) {
    let level = f64::from(percent) / 100.0 * f64::from(Volume::NORMAL.0);
    volume.scale(Volume(level.round() as u32));
}

#[cfg(test)]
mod tests;
