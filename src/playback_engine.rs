//! Playback state and scheduling are independent of the egui event loop.
use crate::{player::{ClockAnchor, Player, Status, KeyEvent}, song::Song, windows_input};
use std::{sync::{Arc, Condvar, Mutex, MutexGuard}, thread::{self, JoinHandle}, time::Duration};

struct State {
    player: Player,
    song: Option<Arc<Song>>,
    live: bool,
    shutdown: bool,
    error: Option<String>,
}

impl State {
    fn release(&self, events: &[KeyEvent]) {
        if self.live && !events.is_empty() {
            let _ = windows_input::dispatch(events);
        }
    }

    fn stop(&mut self) {
        let events = self.player.stop();
        self.release(&events);
        if self.live { windows_input::release_every_key(); }
        self.error = None;
    }

    fn pause(&mut self) {
        let events = self.player.pause();
        self.release(&events);
        if self.live { windows_input::release_every_key(); }
    }

    fn step(&mut self) {
        let _ = windows_input::flush_pending_releases();
        let Some(song) = self.song.clone() else { return };
        let status = self.player.status;
        if self.live && (status == Status::Playing
            || (status == Status::Armed && self.player.countdown() == 0))
            && !windows_input::sky_is_foreground()
        {
            self.pause();
            self.error = Some("Paused: Sky game window lost focus.".into());
            return;
        }
        let events = self.player.tick(&song);
        if self.live && !events.is_empty() {
            if let Err(error) = windows_input::dispatch(&events) {
                self.pause();
                self.error = Some(format!("Input error: {error}"));
            }
        }
    }

    fn wait(&self) -> Duration {
        if matches!(self.player.status, Status::Armed | Status::Playing) {
            if let Some(song) = self.song.as_ref() {
                return self.player.next_wait(song);
            }
        }
        if windows_input::has_pending_releases() {
            Duration::from_millis(100)
        } else {
            Duration::from_secs(30)
        }
    }
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

pub struct PlaybackEngine {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl PlaybackEngine {
    pub fn new(speed: f32, ctx: eframe::egui::Context) -> Self {
        let mut player = Player::default();
        player.set_speed(speed);
        let shared = Arc::new(Shared {
            state: Mutex::new(State { player, song: None, live: false, shutdown: false, error: None }),
            changed: Condvar::new(),
        });
        let task = Arc::clone(&shared);
        let worker = thread::Builder::new().name("sky-playback-engine".into()).spawn(move || {
            let mut state = task.state.lock().unwrap_or_else(|p| p.into_inner());
            while !state.shutdown {
                let before = state.player.status;
                let had_error = state.error.is_some();
                state.step();
                let repaint = before != state.player.status || (!had_error && state.error.is_some());
                let wait = state.wait();
                if repaint {
                    drop(state);
                    ctx.request_repaint();
                    state = task.state.lock().unwrap_or_else(|p| p.into_inner());
                    if state.shutdown { break; }
                    // Re-evaluate after unlocking: a UI command may have changed the deadline.
                    continue;
                }
                state = task.changed.wait_timeout(state, wait).unwrap_or_else(|p| p.into_inner()).0;
            }
            state.stop();
        }).ok();
        Self { shared, worker }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.shared.state.lock().unwrap_or_else(|p| p.into_inner())
    }
    fn change<T>(&self, action: impl FnOnce(&mut State) -> T) -> T {
        let mut state = self.lock();
        let result = action(&mut state);
        self.shared.changed.notify_one();
        result
    }

    pub fn set_song(&self, song: Option<&Song>) {
        let song = song.map(|song| Arc::new(song.clone()));
        self.change(|state| { state.stop(); state.song = song; });
    }
    pub fn set_live(&self, live: bool) {
        self.change(|state| { state.stop(); state.live = live; });
    }
    pub fn status(&self) -> Status { self.lock().player.status }
    pub fn speed(&self) -> f32 { self.lock().player.speed() }
    pub fn position_ms(&self, song: &Song) -> u64 { self.lock().player.position_ms(song) }
    pub fn countdown(&self) -> u64 { self.lock().player.countdown() }
    pub fn anchor(&self) -> ClockAnchor { self.lock().player.anchor() }
    pub fn set_speed(&self, speed: f32) { self.change(|s| s.player.set_speed(speed)); }
    pub fn stop(&self) { self.change(State::stop); }
    pub fn pause(&self) { self.change(State::pause); }
    pub fn start(&self, delay: Duration) -> Option<ClockAnchor> {
        self.change(|s| {
            if self.worker.as_ref().is_none_or(|w| w.is_finished()) {
                s.error = Some("Input error: playback scheduler unavailable".into());
                return None;
            }
            if s.song.is_none() { return None; }
            s.error = None;
            let releases = s.player.start(delay);
            s.release(&releases);
            Some(s.player.anchor())
        })
    }
    pub fn resume(&self, delay: Duration) -> Option<ClockAnchor> {
        self.change(|s| {
            if self.worker.as_ref().is_none_or(|w| w.is_finished()) {
                s.error = Some("Input error: playback scheduler unavailable".into());
                return None;
            }
            if s.player.status != Status::Paused { return None; }
            s.error = None;
            s.player.resume(delay);
            Some(s.player.anchor())
        })
    }
    pub fn seek(&self, song: &Song, target: u64) -> ClockAnchor {
        self.change(|s| {
            if s.player.status == Status::Armed { s.pause(); }
            let releases = s.player.seek(song, target);
            s.release(&releases);
            if matches!(s.player.status, Status::Stopped | Status::Finished) {
                s.player.status = Status::Paused;
            }
            s.error = None;
            s.player.anchor()
        })
    }
    pub fn take_error(&self) -> Option<String> { self.lock().error.take() }
}

impl Drop for PlaybackEngine {
    fn drop(&mut self) {
        self.change(|s| { s.stop(); s.shutdown = true; });
        if let Some(worker) = self.worker.take() { let _ = worker.join(); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::Note;
    #[test]
    fn preview_finishes_without_ui_frames() {
        let engine = PlaybackEngine::new(1.0, eframe::egui::Context::default());
        let song = Song { name: "test".into(), notes: vec![Note { time_ms: 0, key: 0, hold_ms: 15 }], duration_ms: 40 };
        engine.set_song(Some(&song));
        assert!(engine.start(Duration::ZERO).is_some());
        let timeout = std::time::Instant::now() + Duration::from_secs(2);
        while engine.status() != Status::Finished && std::time::Instant::now() < timeout {
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(engine.status(), Status::Finished);
    }
    #[test]
    fn stop_and_seek_are_synchronous() {
        let engine = PlaybackEngine::new(1.0, eframe::egui::Context::default());
        let song = Song { name: "test".into(), notes: vec![Note { time_ms: 0, key: 0, hold_ms: 15 }], duration_ms: 1000 };
        engine.set_song(Some(&song));
        engine.start(Duration::from_secs(2));
        assert_eq!(engine.status(), Status::Armed);
        engine.seek(&song, 500);
        assert_eq!(engine.status(), Status::Paused);
        assert_eq!(engine.position_ms(&song), 500);
        engine.stop();
        assert_eq!(engine.status(), Status::Stopped);
        assert_eq!(engine.position_ms(&song), 0);
    }
}
