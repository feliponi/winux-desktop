use std::{path::PathBuf, process::Command, sync::mpsc::RecvTimeoutError};

use super::*;
use crate::testing::Running;

/// A sound server that plays nothing, for one test alone.
struct Server {
    socket: PathBuf,
    process: Option<Running>,
}

impl Server {
    fn new(name: &str) -> Self {
        let file = format!("winux-sound-{name}-{}", std::process::id());
        Self { socket: std::env::temp_dir().join(file), process: None }
    }

    fn start(&mut self) {
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../../scripts/test-sound-server.sh");
        // The first time it downloads the server, which must not count as waiting for it.
        assert!(Command::new(script).status().unwrap().success(), "the tests need {script}");
        let child = Command::new(script).arg(&self.socket).spawn().unwrap();
        self.process = Some(Running(child));
    }

    fn follow(&self) -> (Requests, Receiver<Option<Sound>>) {
        let (sender, states) = channel();
        let address = format!("unix:{}", self.socket.display());
        let requests = start(Some(address), move |sound| {
            let _ = sender.send(sound);
        });
        (requests.unwrap(), states)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.process = None;
        let _ = std::fs::remove_file(&self.socket);
        let _ = std::fs::remove_dir_all(self.socket.with_extension("d"));
    }
}

fn wait(states: &Receiver<Option<Sound>>, wanted: impl Fn(Option<&Sound>) -> bool) {
    let end = Instant::now() + Duration::from_secs(15);
    let mut last = None;
    while let Ok(state) = states.recv_timeout(end.saturating_duration_since(Instant::now())) {
        if wanted(state.as_ref()) {
            return;
        }
        last = Some(state);
    }
    panic!("the wanted state did not come, the last was {last:?}");
}

/// Name, percent and mute of the chosen device.
fn chosen(sound: Option<&Sound>, kind: Kind) -> Option<(&str, u8, bool)> {
    let device = sound?.chosen(kind)?;
    Some((&device.name, device.percent, device.muted))
}

#[test]
fn volume_mute_and_choice() {
    let mut server = Server::new("volume");
    server.start();
    let (requests, states) = server.follow();
    wait(&states, |sound| {
        let labels = |kind| -> Option<Vec<&str>> {
            Some(sound?.devices(kind).iter().map(|device| device.label.as_str()).collect())
        };
        labels(Kind::Output) == Some(vec!["Speakers", "Headset"])
            && labels(Kind::Input) == Some(vec!["Microphone", "Webcam"])
    });
    // Another program sees what this one does, and the other way round.
    let (other, seen) = server.follow();
    wait(&seen, |sound| chosen(sound, Kind::Output) == Some(("speakers", 100, false)));

    requests.send(Request::SetVolume(Kind::Output, 40));
    wait(&seen, |sound| chosen(sound, Kind::Output) == Some(("speakers", 40, false)));
    // Quick steps add up.
    for _ in 0..10 {
        requests.send(Request::ChangeVolume(Kind::Output, 5));
    }
    wait(&seen, |sound| chosen(sound, Kind::Output) == Some(("speakers", 90, false)));
    other.send(Request::ToggleMute(Kind::Output));
    wait(&states, |sound| chosen(sound, Kind::Output) == Some(("speakers", 90, true)));
    requests.send(Request::ChangeVolume(Kind::Output, 5));
    wait(&seen, |sound| chosen(sound, Kind::Output) == Some(("speakers", 95, false)));

    requests.send(Request::Choose(Kind::Output, "headset".into()));
    requests.send(Request::Choose(Kind::Output, "missing".into()));
    wait(&seen, |sound| chosen(sound, Kind::Output) == Some(("headset", 100, false)));
    requests.send(Request::Choose(Kind::Input, "webcam".into()));
    requests.send(Request::ToggleMute(Kind::Input));
    wait(&seen, |sound| chosen(sound, Kind::Input) == Some(("webcam", 100, true)));
}

#[test]
fn the_server_may_start_late_and_come_back() {
    let mut server = Server::new("late");
    let (requests, states) = server.follow();
    assert_eq!(states.recv_timeout(Duration::from_millis(200)), Err(RecvTimeoutError::Timeout));
    // Must not be carried out later.
    requests.send(Request::SetVolume(Kind::Output, 1));
    server.start();
    wait(&states, |sound| chosen(sound, Kind::Output) == Some(("speakers", 100, false)));
    server.process = None;
    wait(&states, |sound| sound.is_none());
    server.start();
    wait(&states, |sound| chosen(sound, Kind::Output) == Some(("speakers", 100, false)));
    // The thread ends with the last one who could ask for something.
    drop(requests);
    let end = Instant::now() + Duration::from_secs(5);
    while states.recv_timeout(end.saturating_duration_since(Instant::now())).is_ok() {}
    assert_eq!(states.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected));
}

#[test]
fn volumes_have_limits_and_keep_the_balance() {
    assert_eq!(
        [changed(98, 5), changed(3, -5), changed(130, 5), changed(130, -5)],
        [100, 0, 130, 125]
    );
    let mut volume = ChannelVolumes::default();
    volume.set(2, Volume(Volume::NORMAL.0 / 2));
    volume.get_mut()[1] = Volume(Volume::NORMAL.0 / 4);
    scale(&mut volume, 100);
    assert_eq!(volume.get()[..2], [Volume::NORMAL, Volume(Volume::NORMAL.0 / 2)]);
}
