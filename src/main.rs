#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod player;
mod queue;
mod playback_engine;
mod song;
mod windows_input;
mod main_view;
mod mini_view;
mod mini_library;
mod ui_text;
mod settings;
mod theme;
mod ui_icons;
mod ui_tokens;
mod i18n;
mod window_shape;
mod audio_preview;
mod update_check;

use eframe::egui;

use player::Status;
use queue::{Playlists, Repeat, Shuffle};
use playback_engine::PlaybackEngine;
use song::Song;
use i18n::Language;
use audio_preview::{AudioPreview, Instrument};
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone)]
enum Action { PlayPause, Previous, Next, CloseMini, Seek(f32), SelectSong(String), ToggleFavorite(String), SelectCollection(Option<String>, bool), ToggleShuffle, CycleRepeat, TogglePlaylistTrack(String, String), CreatePlaylist(String), DeletePlaylist(String) }

#[derive(Clone)]
struct MiniSnapshot {
    song: String,
    status: Status,
    progress: f32,
    time: String,
    countdown: u64,
    duration_ms: u64,
    seek_revision: u64,
    status_line: String,
    has_song: bool,
    dark_theme: bool,
    language: Language,
    title_override: Option<String>,
    library: Arc<Vec<mini_library::SongEntry>>,
    selected_file: Option<String>,
    favorites: Arc<std::collections::BTreeSet<String>>,
    playlists: Arc<Playlists>,
    active_playlist: Option<String>,
    favorites_only: bool,
    repeat: Repeat,
    shuffle: bool,
}

impl Default for MiniSnapshot {
    fn default() -> Self {
        Self {
            song: "Композиция не выбрана".into(),
            status: Status::Stopped,
            progress: 0.0,
            time: "00:00 / 00:00".into(),
            countdown: 0,
            duration_ms: 0,
            seek_revision: 0,
            status_line: "Выберите композицию из вашей библиотеки.".into(),
            has_song: false,
            dark_theme: false,
            language: Language::Ru,
            title_override: None,
            library: Arc::new(Vec::new()),
            selected_file: None,
            favorites: Arc::new(std::collections::BTreeSet::new()),
            playlists: Arc::new(Playlists::new()), active_playlist: None, favorites_only: false, repeat: Repeat::Off, shuffle: false,
        }
    }
}

#[derive(Default)]
struct LibraryFilterCache {
    search: String,
    favorites_only: bool,
    revision: u64,
    matches: Vec<usize>,
    initialized: bool,
}

struct MusicApp {
    files: Vec<PathBuf>,
    search: String,
    selected: Option<usize>,
    song: Option<Song>,
    player: PlaybackEngine,
    audio_preview: AudioPreview,
    instrument: Instrument,
    instrument_menu_open: bool,
    audio_error: Option<String>,
    mini_open: bool,
    live_input: bool,
    message: String,
    shared: Arc<Mutex<MiniSnapshot>>,
    actions: Arc<Mutex<Vec<Action>>>,
    mini_seek: Arc<Mutex<mini_view::SeekVisualState>>,
    mini_fold: Arc<Mutex<mini_view::MiniFoldState>>,
    mini_library_state: Arc<Mutex<mini_library::LibraryState>>,
    mini_library: Arc<Vec<mini_library::SongEntry>>,
    seek_revision: u64,
    descending: bool,
    library_scroll: f32,
    favorites_only: bool,
    favorites: Arc<std::collections::BTreeSet<String>>,
    playlists: Arc<Playlists>,
    active_playlist: Option<String>,
    repeat: Repeat,
    shuffle: bool,
    shuffle_state: Shuffle,
    playlist_edit: String,
    collections_dirty: bool,
    library_revision: u64,
    filtered_library: LibraryFilterCache,
    delete_candidate: Option<usize>,
    finished_recently: bool,
    settings: settings::Settings,
    last_saved: Option<std::time::Instant>,
    mini_position: Arc<Mutex<Option<[f32; 2]>>>,
    mini_needs_position: bool,
    dark_theme: bool,
    language: Language,
    delay_seconds: u64,
    auto_next: bool,
    settings_open: bool,
    update_state: Arc<Mutex<update_check::UpdateState>>,
    song_titles: std::collections::BTreeMap<String, String>,
    rename_candidate: Option<usize>,
    rename_text: String,
    rename_error: String,
    rename_focus: bool,
}

impl MusicApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let preferences = settings::Settings::load();
        cc.egui_ctx.set_theme(if preferences.dark_theme { egui::Theme::Dark } else { egui::Theme::Light });
        let player = PlaybackEngine::new(preferences.speed, cc.egui_ctx.clone());
        let mut app = Self {
            files: vec![],
            search: String::new(),
            selected: None,
            song: None,
            player,
            audio_preview: AudioPreview::new(preferences.instrument),
            instrument: preferences.instrument,
            instrument_menu_open: false,
            audio_error: None,
            mini_open: preferences.mini_open,
            live_input: false,
            message: "Ready. Preview is active; game input is OFF.".into(),
            shared: Arc::new(Mutex::new(MiniSnapshot::default())),
            actions: Arc::new(Mutex::new(Vec::new())),
            mini_seek: Arc::new(Mutex::new(mini_view::SeekVisualState::default())),
            mini_fold: Arc::new(Mutex::new(mini_view::MiniFoldState::default())),
            mini_library_state: Arc::new(Mutex::new(mini_library::LibraryState::default())),
            mini_library: Arc::new(Vec::new()),
            seek_revision: 0,
            descending: preferences.descending,
            library_scroll: 0.0,
            favorites_only: preferences.favorites_only,
            favorites: Arc::new(preferences.favorites.clone()),
            playlists: Arc::new(preferences.playlists.clone()), active_playlist: preferences.active_playlist.clone(),
            repeat: preferences.repeat, shuffle: preferences.shuffle, shuffle_state: Shuffle::default(), playlist_edit: String::new(),
            collections_dirty: false,
            library_revision: 0,
            filtered_library: LibraryFilterCache::default(),
            delete_candidate: None,
            finished_recently: false,
            settings: preferences.clone(),
            last_saved: None,
            mini_position: Arc::new(Mutex::new(preferences.mini_position)),
            mini_needs_position: true,
            dark_theme: preferences.dark_theme,
            language: preferences.language,
            delay_seconds: preferences.delay_seconds,
            auto_next: preferences.auto_next,
            settings_open: false,
            update_state: Arc::new(Mutex::new(update_check::UpdateState::Idle)),
            song_titles: preferences.song_titles.clone(),
            rename_candidate: None,
            rename_text: String::new(),
            rename_error: String::new(),
            rename_focus: false,
        };
        app.refresh();
        if let Some(saved) = preferences.selected_file.as_deref() {
            if let Some(index) = app.files.iter().position(|p| p.file_name().is_some_and(|n| n.to_string_lossy() == saved)) {
                app.load(index);
            }
        }
        app
    }

    fn song_dir() -> PathBuf {
        
        let portable = std::env::current_exe().ok()
            .and_then(|exe| exe.parent().map(|parent| parent.join("songs")));
        if let Some(dir) = portable.as_ref() {
            if dir.is_dir() { return dir.clone(); }
        }
        #[cfg(debug_assertions)]
        {
            let development = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("songs");
            if development.is_dir() { return development; }
        }
        portable.unwrap_or_else(|| PathBuf::from("songs"))
    }

    fn song_key(&self, index: usize) -> Option<String> {
        self.files.get(index)?.file_name().map(|name| name.to_string_lossy().to_string())
    }

    fn title_for_path(path: &std::path::Path, titles: &std::collections::BTreeMap<String, String>) -> String {
        if let Some(label) = path.file_name().and_then(|name| titles.get(&name.to_string_lossy().to_string())) {
            return label.clone();
        }
        path.file_stem().map(|s| s.to_string_lossy().replace('_', " "))
            .unwrap_or_default()
            .split(" - ").next().unwrap_or("").to_owned()
    }

    fn display_title(&self, index: usize) -> String {
        self.files.get(index)
            .map(|path| Self::title_for_path(path, &self.song_titles))
            .unwrap_or_default()
    }

    fn begin_rename(&mut self, index: usize) {
        if self.song_key(index).is_none() { return; }
        self.rename_text = self.display_title(index);
        self.rename_error.clear();
        self.rename_focus = true;
        self.rename_candidate = Some(index);
    }

    fn finish_rename(&mut self) {
        let Some(index) = self.rename_candidate else { return };
        let Some(key) = self.song_key(index) else { self.rename_candidate = None; return };
        let Some(title) = settings::valid_title(&self.rename_text) else {
            self.rename_error = self.language.tr("invalid_title").into();
            return;
        };
        let selected_path = self.selected.and_then(|i| self.files.get(i).cloned());
        self.song_titles.insert(key, title);
        self.collections_dirty = true;
        self.sort_files();
        self.selected = selected_path.and_then(|p| self.files.iter().position(|file| file == &p));
        self.rename_candidate = None;
        self.rename_error.clear();
        self.message = self.language.tr("label_saved").into();
        self.save_preferences(true);
    }

    fn sort_files(&mut self) {
        self.files.sort_by(|a,b| {
            let a_name = Self::title_for_path(a, &self.song_titles).to_lowercase();
            let b_name = Self::title_for_path(b, &self.song_titles).to_lowercase();
            a_name.cmp(&b_name).then_with(|| a.cmp(b))
        });
        if self.descending { self.files.reverse(); }
        self.shuffle_state.reset();
        self.library_revision = self.library_revision.wrapping_add(1);
        self.mini_library = Arc::new(self.files.iter().filter_map(|path| {
            let key = path.file_name()?.to_string_lossy().to_string();
            Some(mini_library::SongEntry {
                key,
                title: Self::title_for_path(path, &self.song_titles),
            })
        }).collect());
    }

    fn toggle_favorite(&mut self, key: &str) {
        if !self.files.iter().any(|path| path.file_name().is_some_and(|name| name.to_string_lossy() == key)) {
            return;
        }
        let favorites = Arc::make_mut(&mut self.favorites);
        if !favorites.remove(key) {
            favorites.insert(key.to_owned());
        }
        self.collections_dirty = true;
        self.shuffle_state.reset();
        self.library_revision = self.library_revision.wrapping_add(1);
        self.library_scroll = 0.0;
        self.save_preferences(true);
    }

    fn toggle_sort(&mut self) {
        let chosen = self.selected.and_then(|i| self.files.get(i).cloned());
        self.descending = !self.descending;
        self.sort_files();
        self.selected = chosen.and_then(|p| self.files.iter().position(|file| file == &p));
        self.library_scroll = 0.0;
    }

    fn status_label(&self) -> String {
        let lang = self.language;
        if !self.live_input && self.audio_error.is_some() { return lang.tr("audio_unavailable").into(); }
        if self.message.starts_with("Import failed:") || self.message.starts_with("File copy failed:") { return self.message.clone(); }
        if self.message.starts_with(lang.tr("imported")) { return self.message.clone(); }
        if self.message.starts_with("Input error: playback scheduler") { return self.message.clone(); }
        if self.song.is_none() { return lang.tr("choose_composition_status").into() }
        match self.player.status() {
            Status::Armed => format!("{} — {} {}", lang.tr("waiting_sky"), self.player.countdown(), lang.tr("seconds")),
            Status::Playing => lang.tr(if self.live_input { "playing_sky" } else { "playing_preview" }).into(),
            Status::Paused => {
                let key = if self.message.contains("lost focus") || self.message.contains("not the foreground") {
                    "paused_focus"
                } else if self.message.starts_with("Input error") {
                    "paused_input"
                } else { "pause" };
                lang.tr(key).into()
            },
            Status::Finished => lang.tr("finished").into(),
            Status::Stopped => lang.tr(if self.finished_recently { "finished_ready" }
                else if self.live_input { "sky_ready" } else { "preview_ready" }).into(),
        }
    }

    fn current_settings(&self) -> settings::Settings {
        settings::Settings {
            speed: self.player.speed(),
            instrument: self.instrument,
            selected_file: self.selected.and_then(|i| self.files.get(i))
                .and_then(|p| p.file_name()).map(|v| v.to_string_lossy().to_string()),
            mini_open: self.mini_open,
            mini_position: *self.mini_position.lock().unwrap_or_else(|p| p.into_inner()),
            descending: self.descending,
            dark_theme: self.dark_theme,
            language: self.language,
            delay_seconds: self.delay_seconds,
            auto_next: self.auto_next,
            song_titles: self.song_titles.clone(),
            favorites: (*self.favorites).clone(),
            playlists: (*self.playlists).clone(), active_playlist: self.active_playlist.clone(),
            favorites_only: self.favorites_only, repeat: self.repeat, shuffle: self.shuffle,
        }
    }

    fn save_preferences(&mut self, force: bool) {
        let selected = self.selected.and_then(|i| self.files.get(i))
            .and_then(|p| p.file_name()).map(|v| v.to_string_lossy());
        let position = *self.mini_position.lock().unwrap_or_else(|p| p.into_inner());
        let changed = self.collections_dirty
            || self.player.speed() != self.settings.speed
            || self.instrument != self.settings.instrument
            || selected.as_deref() != self.settings.selected_file.as_deref()
            || self.mini_open != self.settings.mini_open
            || position != self.settings.mini_position
            || self.descending != self.settings.descending
            || self.dark_theme != self.settings.dark_theme
            || self.language != self.settings.language
            || self.delay_seconds != self.settings.delay_seconds
            || self.auto_next != self.settings.auto_next;
        if changed && (force || self.last_saved.is_none_or(|t| t.elapsed() >= Duration::from_secs(1))) {
            let next = self.current_settings();
            if let Err(err) = next.save() {
                self.message = format!("Settings could not be saved: {err}");
            } else {
                self.settings = next;
                self.collections_dirty = false;
                self.last_saved = Some(std::time::Instant::now());
            }
        }
    }

    fn collection_changed(&mut self) {
        self.collections_dirty = true;
        self.library_revision = self.library_revision.wrapping_add(1);
        self.library_scroll = 0.0;
        self.shuffle_state.reset();
        self.save_preferences(true);
    }

    fn select_collection(&mut self, name: Option<String>, favorites: bool) {
        if name.as_ref().is_some_and(|n| !self.playlists.contains_key(n)) { return; }
        self.favorites_only = name.is_none() && favorites;
        self.active_playlist = name;
        self.collection_changed();
    }

    fn create_playlist(&mut self) {
        let Some(name) = settings::valid_title(&self.playlist_edit) else { return };
        if self.playlists.len() >= 100 || self.playlists.contains_key(&name) { return; }
        Arc::make_mut(&mut self.playlists).insert(name.clone(), Vec::new());
        self.playlist_edit.clear();
        self.select_collection(Some(name), false);
    }

    fn delete_playlist(&mut self, name: &str) {
        if Arc::make_mut(&mut self.playlists).remove(name).is_some() {
            if self.active_playlist.as_deref() == Some(name) { self.active_playlist = None; }
            self.collection_changed();
        }
    }

    fn toggle_playlist_track(&mut self, name: &str, key: &str) {
        if !self.files.iter().any(|p| p.file_name().is_some_and(|n| n.to_string_lossy() == key)) { return; }
        let total: usize = self.playlists.values().map(Vec::len).sum();
        if let Some(list) = Arc::make_mut(&mut self.playlists).get_mut(name) {
            if let Some(i) = list.iter().position(|k| k == key) { list.remove(i); }
            else if list.len() < 5000 && total < 20000 { list.push(key.to_owned()); }
            else { return; }
            self.collection_changed();
        }
    }

    fn toggle_shuffle(&mut self) { self.shuffle = !self.shuffle; self.collection_changed(); }
    fn cycle_repeat(&mut self) { self.repeat = self.repeat.cycle(); self.collection_changed(); }
    fn queue_indices(&self) -> Vec<usize> {
        let keys: Vec<_> = self.files.iter().map(|p| p.file_name().unwrap_or_default().to_string_lossy().to_string()).collect();
        queue::ordered_indices(&keys, self.active_playlist.as_ref().and_then(|name| self.playlists.get(name)),
            self.favorites_only.then_some(self.favorites.as_ref()))
    }

    fn matched_songs(&mut self) -> &[usize] {
        if !self.filtered_library.initialized
            || self.filtered_library.revision != self.library_revision
            || self.filtered_library.search != self.search
            || self.filtered_library.favorites_only != self.favorites_only
        {
            let needle = self.search.to_lowercase();
            self.filtered_library.matches = self.queue_indices().into_iter().filter(|&i| {
                let name = Self::title_for_path(&self.files[i], &self.song_titles);
                needle.is_empty() || name.to_lowercase().contains(&needle)
            }).collect();
            self.filtered_library.search.clone_from(&self.search);
            self.filtered_library.favorites_only = self.favorites_only;
            self.filtered_library.revision = self.library_revision;
            self.filtered_library.initialized = true;
        }
        &self.filtered_library.matches
    }

    fn refresh(&mut self) {
        let chosen = self.selected.and_then(|i| self.files.get(i).cloned());
        let dir = Self::song_dir();
        let _ = fs::create_dir_all(&dir);
        self.files = fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.ok().map(|x| x.path()))
            .filter(|path| path.is_file() && path.extension().is_some_and(|x| {
                let ext = x.to_string_lossy().to_ascii_lowercase();
                ["txt", "json", "skysheet"].contains(&ext.as_str())
            }))
            .collect();
        self.sort_files();
        self.selected = chosen.and_then(|p| self.files.iter().position(|file| file == &p));
        if self.selected.is_none() && self.song.is_some() {
            self.stop();
            self.player.set_song(None);
            self.song = None;
        }
    }

    fn delete_song(&mut self, index: usize) {
        let Some(path) = self.files.get(index).cloned() else { return };
        let preserved = self.selected.filter(|i| *i != index)
            .and_then(|i| self.files.get(i).cloned());
        match fs::remove_file(&path) {
            Ok(()) => {
                if let Some(key) = path.file_name().map(|v| v.to_string_lossy().to_string()) {
                    self.song_titles.remove(&key);
                    for list in Arc::make_mut(&mut self.playlists).values_mut() { list.retain(|k| k != &key); }
                    if Arc::make_mut(&mut self.favorites).remove(&key) { self.collections_dirty = true; }
                    self.collections_dirty = true;
                }
                if self.selected == Some(index) {
                    self.stop();
                    self.song = None;
                    self.player.set_song(None);
                    self.selected = None;
                }
                self.refresh();
                self.selected = preserved.and_then(|p| self.files.iter().position(|item| item == &p));
                self.message = "Композиция удалена из библиотеки.".into();
            }
            Err(err) => self.message = format!("Не удалось удалить: {err}"),
        }
        self.delete_candidate = None;
        self.save_preferences(true);
    }

    fn load(&mut self, index: usize) -> bool {
        self.stop();
        let Some(path) = self.files.get(index) else { return false };
        match song::read_song(path) {
            Ok(song) => {
                self.message = format!("Loaded {} notes.", song.notes.len());
                self.player.set_song(Some(&song));
                self.song = Some(song);
                self.selected = Some(index);
                self.finished_recently = false;
                true
            }
            Err(e) => {
                self.player.set_song(None);
                self.song = None;
                self.selected = Some(index);
                self.message = format!("Import failed: {e}");
                false
            }
        }
    }

    fn import(&mut self) {
        if let Some(sources) = rfd::FileDialog::new()
            .add_filter(self.language.tr("file_filter"), &["txt", "json", "skysheet"])
            .pick_files()
        {
            let mut imported = Vec::new();
            let mut failed = 0;
            for source in sources {
                let Some(filename) = source.file_name() else { failed += 1; continue };
                let destination = Self::song_dir().join(filename);
                if destination == source { continue; }
                match song::import_song(&source, &destination) {
                    Ok(()) => imported.push(destination),
                    Err(_) => failed += 1,
                }
            }
            self.refresh();
            if let Some(name) = self.active_playlist.clone() {
                let keys = imported.iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()));
                if queue::append_tracks(Arc::make_mut(&mut self.playlists), &name, keys) {
                    self.collection_changed();
                }
            }
            if let Some(index) = imported.first().and_then(|p| self.files.iter().position(|f| f == p)) { self.load(index); }
            self.message = format!("{}: {} · {}: {}", self.language.tr("imported"), imported.len(), self.language.tr("skipped"), failed);
        }
    }

    fn stop(&mut self) {
        self.audio_preview.stop();
        self.finished_recently = false;
        self.player.stop();
    }

    fn set_speed(&mut self, speed: f32) {
        self.player.set_speed(speed);
        if !self.live_input && self.player.status() == Status::Playing {
            self.audio_preview.update_anchor(self.player.anchor());
        }
    }

    fn play_pause(&mut self) {
        self.audio_error = None;
        if self.song.is_none() {
            self.message = "Choose a song first.".into();
            return;
        }
        match self.player.status() {
            Status::Playing | Status::Armed => {
                self.player.pause();
                self.audio_preview.stop();
                self.message = "Paused.".into();
            }
            Status::Paused => {
                self.finished_recently = false;
                let Some(anchor) = self.player.resume(if self.live_input { Duration::from_secs(self.delay_seconds) } else { Duration::ZERO }) else { return };
                if !self.live_input {
                    if let Some(song) = self.song.as_ref() {
                        self.audio_preview.play_at(song, anchor);
                    }
                }
                self.message = "Resuming.".into();
            }
            Status::Stopped | Status::Finished => {
                self.finished_recently = false;
                let Some(anchor) = self.player.start(if self.live_input { Duration::from_secs(self.delay_seconds) } else { Duration::ZERO }) else { return };
                if !self.live_input {
                    if let Some(song) = self.song.as_ref() {
                        self.audio_preview.play_at(song, anchor);
                    }
                }
                self.message = if self.live_input {
                    format!("Switch to Sky within {} seconds. Stops if game loses focus.", self.delay_seconds)
                } else {
                    "Preview playing (no keyboard input).".into()
                };
            }
        }
    }

    fn seek_fraction(&mut self, fraction: f32) {
        let Some(song) = self.song.as_ref() else { return };
        let duration = song.duration_ms;
        let target = ((fraction.clamp(0.0, 1.0)) * duration as f32) as u64;
        let anchor = self.player.seek(song, target);
        self.audio_preview.stop();
        if !self.live_input && self.player.status() == Status::Playing {
            self.audio_preview.play_at(song, anchor);
        }
        self.seek_revision = self.seek_revision.wrapping_add(1);
        self.message = format!("Position: {}.", format_time(target));
    }

    #[cfg(test)]
    fn next_auto_index(selected: Option<usize>, count: usize) -> Option<usize> {
        selected.and_then(|index| (index + 1 < count).then_some(index + 1))
    }

    fn navigate(&mut self, backwards: bool, automatic: bool) -> bool {
        let q = self.queue_indices();
        let wrap = !automatic || self.repeat == Repeat::All;
        if automatic && self.repeat == Repeat::One && self.song.is_some() {
            self.play_pause();
            return true;
        }
        if self.shuffle && !backwards {
            for _ in 0..q.len() {
                let Some(index) = self.shuffle_state.choose(&q, self.selected, wrap) else { break };
                if self.load(index) { return true; }
            }
            return false;
        }
        if self.shuffle && backwards {
            if let Some(index) = self.shuffle_state.previous() {
                if q.contains(&index) && self.load(index) { return true; }
            }
        }
        for index in queue::candidates(&q, self.selected, backwards, wrap) {
            if self.load(index) { return true; }
        }
        false
    }

    fn manual_navigate(&mut self, backwards: bool) {
        let playing = matches!(self.player.status(), Status::Playing | Status::Armed);
        if self.navigate(backwards, false) && playing { self.play_pause(); }
    }

    fn advance(&mut self) { self.manual_navigate(false); }

    fn process(&mut self) {
        
        
        if self.live_input && self.player.status() == Status::Paused
            && (self.message.contains("lost focus") || self.message.contains("not the foreground"))
            && windows_input::sky_is_foreground()
        {
            self.message = "Paused. Sky focus restored; press Play to resume.".into();
        }
        
        
        if let Some(error) = self.player.take_error() { self.message = error; }
        if let Err(error) = self.audio_preview.poll() {
            self.audio_error = Some(error);
            self.audio_preview.stop();
            if !self.live_input && self.player.status() == Status::Playing {
                self.player.pause();
            }
        }
        let actions = {
            let mut queue = self.actions.lock().unwrap_or_else(|p| p.into_inner());
            std::mem::take(&mut *queue)
        };
        for action in actions {
            match action {
                Action::PlayPause => self.play_pause(),
                Action::Previous => self.previous(),
                Action::Next => self.advance(),
                Action::CloseMini => {
                    self.mini_open = false;
                    self.mini_needs_position = true;
                },
                Action::Seek(fraction) => self.seek_fraction(fraction),
                Action::ToggleFavorite(key) => self.toggle_favorite(&key),
                Action::SelectCollection(name, fav) => self.select_collection(name, fav),
                Action::ToggleShuffle => self.toggle_shuffle(),
                Action::CycleRepeat => self.cycle_repeat(),
                Action::TogglePlaylistTrack(name, key) => self.toggle_playlist_track(&name, &key),
                Action::CreatePlaylist(name) => { self.playlist_edit = name; self.create_playlist(); },
                Action::DeletePlaylist(name) => self.delete_playlist(&name),
                Action::SelectSong(key) => {
                    if let Some(index) = self.files.iter().position(|path| {
                        path.file_name().is_some_and(|name| name.to_string_lossy() == key)
                    }) {
                        self.load(index);
                    }
                },
            }
        }

        if self.player.status() == Status::Finished {
            let repeat_one = self.repeat == Repeat::One;
            let started = (self.auto_next || self.repeat != Repeat::Off) && self.navigate(false, true);
            if started && !repeat_one { self.play_pause(); }
            if !started {
                if self.song.is_none() { self.audio_preview.stop(); }
                self.finished_recently = true;
                self.player.stop();
                if self.song.is_some() { self.message = "Song finished. Ready to replay.".into(); }
            }
        }
    }

    fn publish_snapshot(&mut self) {
        if self.song.is_none() {
            let mut empty = MiniSnapshot::default();
            empty.dark_theme = self.dark_theme;
            empty.language = self.language;
            empty.song = self.language.tr("no_song").into();
            empty.status_line = self.status_label();
            empty.library = self.mini_library.clone();
            empty.favorites = Arc::clone(&self.favorites);
            empty.playlists = self.playlists.clone(); empty.active_playlist = self.active_playlist.clone();
            empty.favorites_only = self.favorites_only; empty.repeat = self.repeat; empty.shuffle = self.shuffle;
            *self.shared.lock().unwrap_or_else(|p| p.into_inner()) = empty;
            return;
        }
        let Some(song) = self.song.as_ref() else { return };
        let duration = song.duration_ms;
        let pos = self.player.position_ms(song);
        let snapshot = MiniSnapshot {
            song: song.name.clone(),
            title_override: self.selected.and_then(|index| self.song_key(index))
                .and_then(|key| self.song_titles.get(&key).cloned()),
            status: self.player.status(),
            progress: if duration == 0 { 0.0 } else { pos as f32 / duration as f32 },
            time: format!("{} / {}", format_time(pos), format_time(duration)),
            countdown: self.player.countdown(),
            duration_ms: duration,
            seek_revision: self.seek_revision,
            status_line: self.status_label(),
            has_song: true,
            dark_theme: self.dark_theme,
            language: self.language,
            library: self.mini_library.clone(),
            selected_file: self.selected.and_then(|i| self.song_key(i)),
            favorites: Arc::clone(&self.favorites),
            playlists: self.playlists.clone(), active_playlist: self.active_playlist.clone(), favorites_only: self.favorites_only,
            repeat: self.repeat, shuffle: self.shuffle,
        };
        *self.shared.lock().unwrap_or_else(|p| p.into_inner()) = snapshot;
    }

    fn mini_player(&mut self, ctx: &egui::Context) {
        if !self.mini_open {
            window_shape::reset_mini();
            *self.mini_fold.lock().unwrap_or_else(|p| p.into_inner()) = mini_view::MiniFoldState::default();
            *self.mini_library_state.lock().unwrap_or_else(|p| p.into_inner()) = mini_library::LibraryState::default();
            return;
        }
        let snapshot = self.shared.clone();
        let actions = self.actions.clone();
        let mini_seek = self.mini_seek.clone();
        let mini_fold = self.mini_fold.clone();
        let library_state = self.mini_library_state.clone();
        let mini_position = self.mini_position.clone();
        let viewport_id = egui::ViewportId::from_hash_of("sky-music-god-mini");
        let mut builder = egui::ViewportBuilder::default()
                .with_title("Sky Music God Mini Player")
                .with_inner_size(mini_view::EXPANDED_SIZE)
                .with_min_inner_size(mini_view::COMPACT_SIZE)
                .with_resizable(false)
                .with_has_shadow(false)
                .with_always_on_top()
                .with_decorations(false)
                .with_transparent(true);
        if self.mini_needs_position {
            if let Some([x, y]) = *self.mini_position.lock().unwrap_or_else(|p| p.into_inner()) {
                builder = builder.with_position(egui::pos2(x, y));
            }
            self.mini_needs_position = false;
        }
        ctx.show_viewport_deferred(
            viewport_id, builder,
            move |ctx, _class| {
                window_shape::clip_mini();

                let mut fold = mini_fold.lock().unwrap_or_else(|p| p.into_inner());
                let mut library = library_state.lock().unwrap_or_else(|p| p.into_inner());
                if fold.progress() > 0.0 { library.set_closed(); }
                let fold_was_animating = fold.animating();
                let library_was_animating = library.animating();
                fold.tick();
                library.tick();
                if fold_was_animating {
                    if let Some((size, position)) = fold.animated_geometry() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(position));
                    }
                } else if library_was_animating {
                    let mini_origin = library.mini_origin.or_else(|| ctx.input(|i| i.viewport().outer_rect.map(|r| library.window_to_mini(r.min))));
                    if let Some(mini_origin) = mini_origin {
                        let extension = library.extension();
                        let outer_position = mini_origin - egui::vec2(0.0, if library.upward { extension } else { 0.0 });
                        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                            mini_view::EXPANDED_SIZE[0], mini_view::EXPANDED_SIZE[1] + extension)));
                        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(outer_position));
                    }
                }
                if !fold_was_animating && !library_was_animating {
                    if let Some(rect) = ctx.input(|i| i.viewport().outer_rect) {
                        let origin = fold.expanded_origin(library.window_to_mini(rect.min));
                        let candidate = [origin.x, origin.y];
                        if candidate.iter().all(|v| v.is_finite() && v.abs() < 10000.0) {
                            *mini_position.lock().unwrap_or_else(|p| p.into_inner()) = Some(candidate);
                        }
                        library.mini_origin = Some(library.window_to_mini(rect.min));
                    }
                }
                let info = snapshot.lock().unwrap_or_else(|p| p.into_inner()).clone();
                ctx.set_theme(if info.dark_theme { egui::Theme::Dark } else { egui::Theme::Light });
                let ctx_commands = ctx.clone();
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE.fill(egui::Color32::TRANSPARENT))
                    .show(ctx, |ui| {
                        mini_view::render(ui, &ctx_commands, &info, &actions, &mini_seek, &mut fold, &mut library);
                    });
            },
        );
    }
}

#[cfg(test)]
mod settings_behaviour_tests {
    use super::MusicApp;
    #[test]
    fn names_are_display_only_and_sort_uses_the_custom_title() {
        use std::{collections::BTreeMap, path::Path};
        let mut titles = BTreeMap::new();
        titles.insert("Sacred_Grove_-_Legend_of_Zelda_Twilight_Princess.txt".to_owned(), "QA Twilight Melody".to_owned());
        let file = Path::new("Sacred_Grove_-_Legend_of_Zelda_Twilight_Princess.txt");
        assert_eq!(MusicApp::title_for_path(file, &titles), "QA Twilight Melody");
        assert_eq!(MusicApp::title_for_path(file, &BTreeMap::new()), "Sacred Grove");
        let mut paths = [
            file.to_path_buf(),
            Path::new("Example_Sky.json").to_path_buf(),
        ];
        paths.sort_by_key(|p| MusicApp::title_for_path(p, &titles).to_lowercase());
        assert_eq!(paths[0].file_name().unwrap().to_string_lossy(), "Example_Sky.json");
    }

    #[test]
    fn auto_next_never_wraps_or_starts_without_a_selection() {
        assert_eq!(MusicApp::next_auto_index(Some(0), 3), Some(1));
        assert_eq!(MusicApp::next_auto_index(Some(1), 3), Some(2));
        assert_eq!(MusicApp::next_auto_index(Some(2), 3), None);
        assert_eq!(MusicApp::next_auto_index(None, 3), None);
        assert_eq!(MusicApp::next_auto_index(Some(0), 1), None);
    }
}

fn format_time(ms: u64) -> String {
    let secs = ms / 1000;
    format!("{:02}:{:02}", secs / 60, secs % 60)
}

impl eframe::App for MusicApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        
        
        egui::Color32::TRANSPARENT.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.process();
        ctx.set_theme(if self.dark_theme { egui::Theme::Dark } else { egui::Theme::Light });
        let previous_mini = self.mini_open;
        self.render_main(ui);
        self.publish_snapshot();
        if previous_mini != self.mini_open { self.mini_needs_position = true; }
        self.mini_player(&ctx);
        self.save_preferences(false);
        
        
        if self.instrument_menu_open
            || (self.live_input && matches!(self.player.status(), Status::Playing | Status::Armed)) {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else if matches!(self.player.status(), Status::Playing | Status::Armed) {
            ctx.request_repaint_after(Duration::from_millis(32));
        } else if windows_input::has_pending_releases()
            || (self.live_input && self.player.status() == Status::Paused
                && (self.message.contains("lost focus") || self.message.contains("not the foreground"))) {
            
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }
}

impl Drop for MusicApp {
    fn drop(&mut self) {
        self.save_preferences(true);
        
        self.player.stop();
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Sky Music God")
            .with_inner_size([736.0, 500.0])
            .with_min_inner_size([736.0, 500.0])
            .with_has_shadow(false)
            .with_decorations(false)
            .with_transparent(true),
        ..Default::default()
    };
    eframe::run_native(
        "Sky Music God",
        options,
        Box::new(|cc| Ok(Box::new(MusicApp::new(cc)))),
    )
}
