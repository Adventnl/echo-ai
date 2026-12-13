use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use echo_protocol::dot::{Capture, Command, ControlEvent, ListenEndReason, ListenMode};
use tokio::sync::{Notify, mpsc};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::{Active, Live, State};
use crate::{ring::Phase, store::Update, turn::Turn};

const EARLY_FRAMES: usize = 8;
const INPUT_FRAMES: usize = 32;

impl Live {
    pub fn control_event(&self, key: Uuid, event: ControlEvent) {
        let mut state = self.state();
        if state.control.as_ref().is_none_or(|link| link.key != key) {
            return;
        }
        match event {
            ControlEvent::MuteState { muted } => {
                set_mute(&mut state, muted);
                state.resume_wake();
            }
            ControlEvent::ListenState { state: mode } => {
                state.private_listen = mode == ListenMode::Local;
                state.resume_wake();
            }
            ControlEvent::Button {
                click_type: 138,
                down: false,
                held_ms,
                muted,
            } if held_ms < 750 => {
                if let Some(muted) = muted {
                    set_mute(&mut state, muted);
                }
                if let Some(turn) = &state.active {
                    turn.stop.cancel();
                } else {
                    self.start(&mut state, None);
                }
            }
            ControlEvent::OwwWake {
                session: Some(session),
                barge,
            } => {
                if let Some(active) = &state.active {
                    if active.session == Some(session) {
                        return;
                    }
                    if barge && state.phase == Some(Phase::Speaking) && state.pending_wake.is_none()
                    {
                        active.stop.cancel();
                        state.pending_wake = Some(session);
                    } else if state.pending_wake != Some(session) {
                        state.command(Command::ListenClose {
                            session,
                            reason: "busy",
                        });
                    }
                    return;
                }
                if state.closed_session != Some(session) {
                    self.start(&mut state, Some(session));
                }
            }
            ControlEvent::ListenEnd { session, reason } => {
                if state.pending_wake == Some(session) {
                    state.pending_wake = None;
                }
                if state.phase == Some(Phase::Listening)
                    && let Some(turn) = state
                        .active
                        .as_ref()
                        .filter(|turn| turn.session == Some(session))
                {
                    match reason {
                        ListenEndReason::MaxOpen => {
                            if turn.input.try_send(Capture::SpeechEnded).is_err() {
                                turn.stop.cancel();
                            }
                        }
                        ListenEndReason::AckTimeout
                        | ListenEndReason::Muted
                        | ListenEndReason::Link => turn.stop.cancel(),
                        ListenEndReason::Other => {}
                    }
                }
            }
            ControlEvent::PlaybackStats => {
                if let Some(turn) = state
                    .active
                    .as_ref()
                    .filter(|turn| turn.draining.load(Ordering::Acquire))
                {
                    turn.playback.notify_one();
                }
            }
            ControlEvent::VolumeState { level } if level <= 127 => {
                if state.volume != Some(level) {
                    state.volume = Some(level);
                    if self.0.updates.try_send(Update::Volume(level)).is_err() {
                        tracing::warn!("could not queue volume update");
                    }
                }
            }
            ControlEvent::Stats { mut values } => {
                values.retain(|key, _| TELEMETRY.contains(&key.as_str()));
                state.stats = values;
            }
            ControlEvent::Log { level, message } => self.log(&level, "device", &message),
            _ => {}
        }
    }

    pub(super) fn start(&self, state: &mut State, session: Option<u32>) {
        let Some(data) = state.data.as_ref().filter(|_| {
            state.muted == Some(false) && state.capable("mic") && state.capable("speaker")
        }) else {
            if let Some(session) = session {
                state.command(Command::ListenClose {
                    session,
                    reason: "unavailable",
                });
            }
            return;
        };
        let Some(control) = state.control.as_ref() else {
            return;
        };
        let (input, capture) = mpsc::channel(INPUT_FRAMES);
        let key = Uuid::new_v4();
        let stop = CancellationToken::new();
        let playback = Arc::new(Notify::new());
        let draining = Arc::new(AtomicBool::new(false));
        let turn = Turn {
            live: self.clone(),
            key,
            session,
            capture,
            stop: stop.clone(),
            playback: playback.clone(),
            draining: draining.clone(),
            commands: control.commands.clone(),
            frames: data.frames.clone(),
        };
        let mut active = Active {
            key,
            session,
            sequence: None,
            input,
            stop,
            playback,
            draining,
        };
        if session.is_some() {
            for frame in state.early.drain(..) {
                push(&mut active, frame);
            }
        }
        state.active = Some(active);
        state.phase = Some(Phase::Listening);
        tokio::spawn(turn.run());
    }

    pub fn capture(&self, key: Uuid, frame: Capture) {
        let mut state = self.state();
        if state.data.as_ref().is_none_or(|data| data.key != key) || state.muted != Some(false) {
            return;
        }
        if let Capture::Pcm {
            session: Some(session),
            ..
        } = &frame
        {
            let current = state.active.as_ref().and_then(|turn| turn.session);
            if current != Some(*session) && state.closed_session != Some(*session) {
                if state.early.len() == EARLY_FRAMES {
                    state.early.pop_front();
                }
                state.early.push_back(frame);
                return;
            }
        }
        if state.phase == Some(Phase::Listening)
            && let Some(turn) = state.active.as_mut()
        {
            push(turn, frame);
        }
    }
}

fn set_mute(state: &mut State, muted: bool) {
    state.muted = Some(muted);
    if muted {
        state.early.clear();
        if let Some(turn) = &state.active {
            turn.stop.cancel();
        }
    }
}

fn push(turn: &mut Active, frame: Capture) {
    if let Capture::Pcm {
        session, sequence, ..
    } = &frame
    {
        if *session != turn.session
            || turn
                .sequence
                .is_some_and(|last| !(1..=32767).contains(&sequence.wrapping_sub(last)))
        {
            return;
        }
        turn.sequence = Some(*sequence);
    } else if turn.session.is_some() {
        return;
    }
    if turn.input.try_send(frame).is_err() {
        turn.stop.cancel();
    }
}

const TELEMETRY: &[&str] = &[
    "wifiSsid",
    "wifiRssi",
    "cpuPct",
    "memUsedMb",
    "memTotalMb",
    "storageUsedMb",
    "storageTotalMb",
    "cpuTempC",
];
