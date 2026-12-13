mod events;

use std::{
    collections::VecDeque,
    net::IpAddr,
    sync::{Arc, Mutex, MutexGuard},
};

use bytes::Bytes;
use echo_protocol::dot::{Capture, Command};
use serde_json::{Map, Value};
use tokio::sync::{Notify, mpsc};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::{
    ring::{self, Palettes, Phase},
    store::{Dot, Log, Update, now_ms},
    turn::Core,
};

type Sender<T> = mpsc::Sender<T>;

#[derive(Clone)]
pub struct Live(Arc<Shared>);

pub struct Shared {
    pub dot: Dot,
    pub core: Core,
    pub defaults: Palettes,
    updates: Sender<Update>,
    state: Mutex<State>,
}

#[derive(Default)]
pub struct State {
    pub control: Option<Control>,
    pub data: Option<Data>,
    pub muted: Option<bool>,
    private_listen: bool,
    pub volume: Option<u8>,
    pub firmware: Option<String>,
    pub rtt_ms: Option<u64>,
    pub stats: Map<String, Value>,
    pub palettes: Palettes,
    pub phase: Option<Phase>,
    active: Option<Active>,
    early: VecDeque<Capture>,
    closed_session: Option<u32>,
    pending_wake: Option<u32>,
}

pub struct Control {
    pub key: Uuid,
    pub peer: IpAddr,
    pub commands: Sender<Command>,
    pub stop: CancellationToken,
    pub capabilities: Vec<String>,
}

pub struct Data {
    pub key: Uuid,
    pub frames: Sender<Bytes>,
    pub stop: CancellationToken,
}

struct Active {
    key: Uuid,
    session: Option<u32>,
    sequence: Option<u16>,
    input: Sender<Capture>,
    stop: CancellationToken,
    playback: Arc<Notify>,
    draining: Arc<std::sync::atomic::AtomicBool>,
}

impl Live {
    pub fn new(dot: Dot, core: Core, palettes: Palettes, updates: Sender<Update>) -> Self {
        let defaults = ring::defaults(&dot.config);
        let volume = dot
            .config
            .get("startupVolume")
            .and_then(Value::as_u64)
            .and_then(|n| n.try_into().ok());
        Self(Arc::new(Shared {
            dot,
            core,
            defaults,
            updates,
            state: Mutex::new(State {
                palettes,
                volume,
                ..State::default()
            }),
        }))
    }

    pub fn shared(&self) -> &Shared {
        &self.0
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().expect("device state lock")
    }

    pub fn attach_control(&self, control: Control, firmware: String) {
        let mut state = self.state();
        state.clear_data();
        if let Some(old) = state.control.replace(control) {
            old.stop.cancel();
        }
        state.firmware = Some(firmware);
        state.muted = None;
        state.private_listen = false;
        state.stats.clear();
        state.rtt_ms = None;
        self.log("info", "controller", "Dot connected over TLS");
    }

    pub fn detach_control(&self, key: Uuid) {
        let mut state = self.state();
        if state
            .control
            .as_ref()
            .is_some_and(|control| control.key == key)
        {
            state.control = None;
            state.clear_data();
            self.log("info", "controller", "Dot disconnected");
        }
    }

    pub fn attach_data(&self, data: Data, peer: IpAddr) -> bool {
        let mut state = self.state();
        if state
            .control
            .as_ref()
            .is_none_or(|control| control.peer != peer)
        {
            return false;
        }
        state.clear_data();
        state.data = Some(data);
        state.resume_wake();
        self.log("info", "controller", "Audio link connected");
        true
    }

    pub fn detach_data(&self, key: Uuid) {
        let mut state = self.state();
        if state.data.as_ref().is_some_and(|data| data.key == key) {
            state.clear_data();
            self.log("info", "controller", "Audio link disconnected");
        }
    }

    pub fn phase(&self, key: Uuid, phase: Phase) {
        let mut state = self.state();
        if state.active.as_ref().is_some_and(|turn| turn.key == key) {
            state.phase = Some(phase);
            if state.capable("led_anim") {
                let colors = self.colors(&state, phase);
                state.command(Command::LedAnim {
                    anim: ring::animation(phase, colors),
                });
            }
        }
    }

    pub fn turn_is_current(&self, key: Uuid) -> bool {
        self.state()
            .active
            .as_ref()
            .is_some_and(|turn| turn.key == key)
    }

    pub fn end_turn(&self, key: Uuid, resume_wake: bool) {
        let mut state = self.state();
        if state.active.as_ref().is_some_and(|turn| turn.key == key) {
            state.clear_turn();
            if let Some(session) = state.pending_wake.take() {
                self.start(&mut state, Some(session));
            } else if resume_wake {
                state.resume_wake();
            }
        }
    }

    pub fn colors<'a>(&'a self, state: &'a State, phase: Phase) -> &'a [String] {
        state
            .palettes
            .get(&phase)
            .unwrap_or(&self.0.defaults[&phase])
    }

    pub fn log(&self, level: &str, source: &str, message: &str) {
        let result = self.0.updates.try_send(Update::Log(Log {
            ts: now_ms(),
            level: level.chars().take(16).collect(),
            source: source.into(),
            message: message
                .chars()
                .filter(|ch| !ch.is_control())
                .take(512)
                .collect(),
        }));
        if result.is_err() {
            tracing::warn!("device log queue unavailable");
        }
    }
}

impl State {
    pub fn capable(&self, capability: &str) -> bool {
        self.control
            .as_ref()
            .is_some_and(|link| link.capabilities.iter().any(|item| item == capability))
    }

    pub fn command(&self, command: Command) -> bool {
        self.control.as_ref().is_some_and(|control| {
            if control.commands.try_send(command).is_ok() {
                return true;
            }
            control.stop.cancel();
            false
        })
    }

    fn resume_wake(&self) {
        if self.private_listen
            && self.muted == Some(false)
            && self.data.is_some()
            && self.active.is_none()
        {
            self.command(Command::MicStart { lock_mic: false });
        }
    }

    fn clear_data(&mut self) {
        if let Some(link) = self.data.take() {
            link.stop.cancel();
        }
        if let Some(turn) = &self.active {
            match turn.session {
                Some(session) => self.command(Command::ListenClose {
                    session,
                    reason: "link",
                }),
                None => self.command(Command::MicStop),
            };
            if self.phase == Some(Phase::Speaking) {
                self.command(Command::SpeakerFlush);
            }
        }
        self.clear_turn();
        self.pending_wake = None;
        self.early.clear();
        self.closed_session = None;
    }

    fn clear_turn(&mut self) {
        if let Some(turn) = self.active.take() {
            self.closed_session = turn.session;
            turn.stop.cancel();
        }
        self.phase = None;
    }
}
