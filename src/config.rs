use crate::api::{QUALITIES, Quality, quality_index};
use crate::app::{
    Art, LastfmSession, Output, PendingPodcastProgress, PendingScrobbles, Theme, ThemeDefinition,
};
use crate::eq::{PRESETS, Preset, index as eq_index};
use crate::queue::Repeat;
use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// No `Debug`: printing the config would print the token.
#[derive(Serialize, Deserialize)]
pub struct Config {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(flatten)]
    pub settings: Settings,
    /// Older configs: `false` — no cover; read once into `art` and not written back.
    #[serde(default = "default_true", skip_serializing)]
    pub covers: bool,
    #[serde(default, deserialize_with = "lenient")]
    pub lastfm_queue: PendingScrobbles,
    #[serde(default, deserialize_with = "lenient")]
    pub podcast_progress: PendingPodcastProgress,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            token: None,
            settings: Settings::default(),
            covers: true,
            lastfm_queue: PendingScrobbles::default(),
            podcast_progress: PendingPodcastProgress::default(),
        }
    }
}

/// What the program remembers between runs, as the settings window and the keys change it.
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub volume: u8,
    /// Nerd Font icons (false — plain Unicode symbols).
    pub icons: bool,
    #[serde(deserialize_with = "lenient")]
    pub theme: Theme,
    /// What «Сейчас играет» shows above the track; not set in older configs (see `Config::covers`).
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub art: Option<Art>,
    /// Equalizer preset, stored by its id.
    #[serde(serialize_with = "by_id", deserialize_with = "preset")]
    pub eq: &'static Preset,
    /// Sound quality, stored by its id.
    #[serde(serialize_with = "by_id", deserialize_with = "quality")]
    pub quality: &'static Quality,
    /// Crossfade: the end of a track overlaps the start of the next one, seconds (0 — off).
    pub crossfade: u8,
    /// A new list starts after the current track instead of cutting it off.
    pub finish_track: bool,
    /// Add the current podcast episode list instead of only the selected episode.
    pub podcast_all: bool,
    #[serde(deserialize_with = "lenient")]
    pub podcast_background: crate::app::Background,
    pub podcast_speed: u16,
    #[serde(deserialize_with = "lenient")]
    pub repeat: Repeat,
    /// Requests go to the API of the music.yandex.ru website instead of the mobile one.
    pub web_api: bool,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub yandex_interface: Option<String>,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub lastfm_interface: Option<String>,
    #[serde(deserialize_with = "lenient")]
    pub output: Output,
    /// The header shows no login and no Plus badge.
    pub hide_account: bool,
    /// The progress bar shows the time left instead of the track's length.
    pub remaining_time: bool,
    pub show_audio_info: bool,
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub download_dir: Option<PathBuf>,
    pub ynison: bool,
    pub autoplay: bool,
    pub ynison_device_id: String,
    /// The connected Last.fm account; its session key is a secret like the token.
    #[serde(deserialize_with = "lenient", skip_serializing_if = "Option::is_none")]
    pub lastfm: Option<LastfmSession>,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            volume: 70,
            icons: true,
            theme: Theme::default(),
            art: None,
            eq: &PRESETS[0],
            quality: &QUALITIES[quality_index("")],
            crossfade: 0,
            finish_track: false,
            podcast_all: true,
            podcast_background: Default::default(),
            podcast_speed: 256,
            repeat: Repeat::Off,
            web_api: false,
            yandex_interface: None,
            lastfm_interface: None,
            output: Output::Auto,
            hide_account: false,
            remaining_time: false,
            show_audio_info: false,
            download_dir: None,
            ynison: false,
            autoplay: false,
            ynison_device_id: String::new(),
            lastfm: None,
        }
    }
}

/// Something stored by its id in the config.
trait Id {
    fn id(&self) -> &'static str;
}

impl Id for &'static Preset {
    fn id(&self) -> &'static str {
        self.id
    }
}

impl Id for &'static Quality {
    fn id(&self) -> &'static str {
        self.id
    }
}

fn by_id<S: Serializer>(v: &impl Id, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(v.id())
}

/// The id as a string; anything else is no id (and gets the default).
fn id<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(serde_json::Value::deserialize(d)?
        .as_str()
        .unwrap_or_default()
        .to_string())
}

/// An unknown preset is the flat one.
fn preset<'de, D: Deserializer<'de>>(d: D) -> Result<&'static Preset, D::Error> {
    Ok(&PRESETS[eq_index(&id(d)?)])
}

/// An unknown quality is the normal one.
fn quality<'de, D: Deserializer<'de>>(d: D) -> Result<&'static Quality, D::Error> {
    Ok(&QUALITIES[quality_index(&id(d)?)])
}

/// An unknown or broken value is the default instead of an error: one stale setting must not throw
/// the whole config (and the token in it) away.
fn lenient<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    Ok(T::deserialize(serde_json::Value::deserialize(d)?).unwrap_or_default())
}

/// Longest allowed crossfade, seconds.
pub const MAX_CROSSFADE: u8 = 15;

fn default_true() -> bool {
    true
}

/// Environment variable `YMUSIC_<name>`.
pub fn env(name: &str) -> Option<OsString> {
    std::env::var_os(format!("YMUSIC_{name}"))
}

/// Like [`env`], as a string (`None` if unset or not valid UTF-8).
pub fn env_str(name: &str) -> Option<String> {
    env(name).and_then(|v| v.into_string().ok())
}

fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_else(|| PathBuf::from("."))
}

pub fn dir() -> PathBuf {
    config_home().join("ymusic")
}

pub fn path() -> PathBuf {
    dir().join("config.json")
}

fn valid_hex(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}

fn valid_background(value: &str) -> bool {
    value == "transparent" || valid_hex(value)
}

fn valid_theme_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
        && id != "transparent"
}

/// Loads user-provided theme definitions from `~/.config/ymusic/themes/*.json`.
pub fn load_themes() -> Vec<ThemeDefinition> {
    let themes_dir = dir().join("themes");
    if let Err(error) = ensure_theme_dir_at(&themes_dir) {
        eprintln!(
            "ymusic: не удалось создать каталог тем {}: {error}",
            themes_dir.display()
        );
        return Vec::new();
    }
    load_themes_from(&themes_dir)
}

fn ensure_theme_dir_at(themes_dir: &Path) -> Result<()> {
    std::fs::create_dir_all(themes_dir)
        .with_context(|| format!("не удалось создать каталог тем {}", themes_dir.display()))
}

fn load_themes_from(theme_dir: &Path) -> Vec<ThemeDefinition> {
    let Ok(entries) = std::fs::read_dir(theme_dir) else {
        return Vec::new();
    };
    let mut themes = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "json"))
        .filter_map(|entry| {
            let path = entry.path();
            let id = path.file_stem()?.to_str()?.to_owned();
            let text = std::fs::read_to_string(&path).ok()?;
            match serde_json::from_str::<ThemeDefinition>(&text) {
                Ok(mut theme)
                    if valid_theme_id(&id)
                        && !theme.name.trim().is_empty()
                        && valid_background(&theme.background)
                        && [
                            &theme.text,
                            &theme.accent,
                            &theme.heart,
                            &theme.error,
                            &theme.sub,
                            &theme.muted,
                            &theme.border,
                            &theme.selection,
                            &theme.on_accent,
                        ]
                        .iter()
                        .all(|color| valid_hex(color)) =>
                {
                    theme.id = id;
                    Some(theme)
                }
                Ok(_) => {
                    eprintln!(
                        "ymusic: тема {} не соответствует строгому формату и пропущена",
                        path.display()
                    );
                    None
                }
                Err(error) => {
                    eprintln!(
                        "ymusic: не удалось прочитать тему {}: {error}",
                        path.display()
                    );
                    None
                }
            }
        })
        .collect::<Vec<_>>();
    themes.sort_by(|a, b| a.id.cmp(&b.id));
    themes
}

impl Config {
    /// A config that fails to parse is moved to `config.json.bak`, so saving the defaults
    /// on exit does not destroy the token and settings in it.
    pub fn load() -> Config {
        if let Err(error) = ensure_theme_dir_at(&dir().join("themes")) {
            eprintln!("ymusic: {error}");
        }
        Self::load_from(&path())
    }

    fn load_from(path: &Path) -> Config {
        let Ok(s) = std::fs::read_to_string(path) else {
            return Config::default();
        };
        match serde_json::from_str(&s) {
            Ok(cfg) => cfg,
            Err(e) => {
                let bak = path.with_extension("json.bak");
                eprintln!("ymusic: не удалось прочитать {}: {e}", path.display());
                match std::fs::rename(path, &bak) {
                    Ok(()) => eprintln!(
                        "ymusic: файл сохранён как {}, используются настройки по умолчанию",
                        bak.display()
                    ),
                    Err(e) => eprintln!(
                        "ymusic: не удалось переименовать его в {}: {e}",
                        bak.display()
                    ),
                }
                Config::default()
            }
        }
    }

    /// Writes a temporary file and renames it over the config: a crash mid-write
    /// never leaves a truncated config, and the result always has mode 0600.
    /// A symlinked config (dotfiles) is written through: its target is replaced, not the link.
    pub fn save(&self) -> Result<()> {
        std::fs::create_dir_all(dir()).context("не удалось создать каталог конфигурации")?;
        ensure_theme_dir_at(&dir().join("themes"))?;
        self.save_to(&path())
    }

    fn save_to(&self, path: &Path) -> Result<()> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let tmp = target.with_extension("json.tmp");
        let _ = std::fs::remove_file(&tmp);
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(serde_json::to_string_pretty(self)?.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, &target)?;
        Ok(())
    }
}

/// Desired settings and a deadline independent of where their changes came from. A failed write
/// keeps both the dirty state and the last successfully saved config, and retries after a delay.
pub struct SaveState {
    desired: Settings,
    queue_revision: u64,
    due: Option<std::time::Instant>,
    failed: bool,
}

impl SaveState {
    pub fn new(saved: &Settings) -> Self {
        Self {
            desired: saved.clone(),
            queue_revision: 0,
            due: None,
            failed: false,
        }
    }
    pub fn observe(&mut self, settings: Settings, queue_revision: u64, now: std::time::Instant) {
        if settings != self.desired || queue_revision != self.queue_revision {
            self.desired = settings;
            self.queue_revision = queue_revision;
            // New input must not indefinitely postpone retry after a disk failure.
            if !self.failed {
                self.due = Some(now + std::time::Duration::from_secs(2));
            }
        }
    }
    pub fn wait(&self, now: std::time::Instant) -> Option<std::time::Duration> {
        self.due.map(|at| at.saturating_duration_since(now))
    }
    pub fn ready(&self, now: std::time::Instant) -> bool {
        self.due.is_some_and(|at| now >= at)
    }
    pub fn flush(
        &mut self,
        cfg: &mut Config,
        queue: PendingScrobbles,
        podcast_progress: PendingPodcastProgress,
        now: std::time::Instant,
        save: impl FnOnce(&Config) -> Result<()>,
    ) -> Result<()> {
        let old = std::mem::replace(&mut cfg.settings, self.desired.clone());
        let old_queue = std::mem::replace(&mut cfg.lastfm_queue, queue);
        let old_progress = std::mem::replace(&mut cfg.podcast_progress, podcast_progress);
        match save(cfg) {
            Ok(()) => {
                self.due = None;
                self.failed = false;
                Ok(())
            }
            Err(e) => {
                cfg.settings = old;
                cfg.lastfm_queue = old_queue;
                cfg.podcast_progress = old_progress;
                self.due = Some(now + std::time::Duration::from_secs(5));
                self.failed = true;
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Config, Settings};
    use std::os::unix::fs::PermissionsExt;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("ymusic-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The file keeps its format: an older config is read as it is, unknown values are defaults
    /// (not a broken config), and the settings are written under the same names.
    #[test]
    fn network_routes_survive_a_config_roundtrip() {
        let old: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(old.settings.yandex_interface, None);
        assert_eq!(old.settings.lastfm_interface, None);
        let config: Config =
            serde_json::from_str(r#"{"yandex_interface":"br-work","lastfm_interface":"tun0"}"#)
                .unwrap();
        let saved = serde_json::to_string(&config).unwrap();
        let loaded: Config = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded.settings.yandex_interface.as_deref(), Some("br-work"));
        assert_eq!(loaded.settings.lastfm_interface.as_deref(), Some("tun0"));
    }

    #[test]
    fn settings_format() {
        use crate::app::{Art, Theme};
        use crate::queue::Repeat;
        let cfg: Config = serde_json::from_str(
            r#"{"token": "t", "volume": 40, "art": "spectrum", "eq": "laptop", "quality": "lq", "repeat": "one",
                "crossfade": 5, "finish_track": true, "web_api": true, "icons": false, "output": "pulse",
                "hide_account": true, "remaining_time": true, "lastfm": {"name": "me", "key": "sk"}}"#,
        )
        .unwrap();
        assert!(!cfg.settings.show_audio_info);
        assert_eq!(cfg.settings.theme, Theme::Transparent);
        let light: Settings = serde_json::from_str(r#"{"theme":"light"}"#).unwrap();
        assert_eq!(light.theme, Theme::Custom("light".into()));
        assert_eq!(serde_json::to_value(&light).unwrap()["theme"], "light");
        let transparent: Settings = serde_json::from_str(r#"{"theme":"transparent"}"#).unwrap();
        assert_eq!(transparent.theme, Theme::Transparent);
        assert_eq!(
            serde_json::to_value(&transparent).unwrap()["theme"],
            "transparent"
        );
        let catppuccin: Settings = serde_json::from_str(r#"{"theme":"catppuccin-blue"}"#).unwrap();
        assert_eq!(catppuccin.theme, Theme::Custom("catppuccin-blue".into()));
        assert_eq!(
            serde_json::to_value(&catppuccin).unwrap()["theme"],
            "catppuccin-blue"
        );
        let audio: Settings = serde_json::from_str(r#"{"show_audio_info":true}"#).unwrap();
        assert!(audio.show_audio_info);
        assert_eq!(
            serde_json::to_value(&audio).unwrap()["show_audio_info"],
            true
        );
        assert!(
            cfg.settings.podcast_all,
            "older configs default to the whole episode list"
        );
        let single: Settings = serde_json::from_str(r#"{"podcast_all":false}"#).unwrap();
        assert!(!single.podcast_all);
        assert_eq!(serde_json::to_value(&single).unwrap()["podcast_all"], false);
        let s = &cfg.settings;
        assert_eq!(
            (s.volume, s.art, s.eq.id, s.quality.id, s.repeat),
            (40, Some(Art::Spectrum), "laptop", "lq", Repeat::One)
        );
        assert!(
            s.finish_track
                && s.web_api
                && !s.icons
                && s.crossfade == 5
                && s.hide_account
                && s.remaining_time
        );
        assert!(
            s.lastfm
                .as_ref()
                .is_some_and(|l| l.name == "me" && l.key == "sk")
        );
        assert_eq!(s.output, crate::app::Output::Pulse);
        let back: serde_json::Value =
            serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(back["art"], "spectrum");
        assert_eq!(back["eq"], "laptop");
        assert_eq!(back["quality"], "lq");
        assert_eq!(back["repeat"], "one");
        assert_eq!(back["output"], "pulse");
        assert_eq!(back["lastfm"]["key"], "sk");

        let lossless: Settings = serde_json::from_str(r#"{"quality":"lossless"}"#).unwrap();
        assert_eq!(lossless.quality.id, "lossless");
        assert_eq!(
            serde_json::to_value(&lossless).unwrap()["quality"],
            "lossless"
        );

        // Stale or empty values, as older versions wrote them: defaults, the token stays.
        let cfg: Config =
            serde_json::from_str(r#"{"token": "t", "art": "", "eq": "gone", "quality": 5, "repeat": "", "output": "jack", "lastfm": "x", "covers": false}"#).unwrap();
        assert_eq!(cfg.token.as_deref(), Some("t"));
        assert!(cfg.settings == Settings::default());
        assert!(!cfg.covers, "the old switch is still read");
        assert!(
            !serde_json::to_string(&cfg).unwrap().contains("covers"),
            "and not written back"
        );
        // A missing file: covers are on.
        assert!(Config::default().covers);
    }

    #[test]
    fn broken_config_is_kept() {
        let d = temp_dir("broken");
        let p = d.join("config.json");
        std::fs::write(&p, r#"{"token": "secret", "volume": 50,}"#).unwrap();
        let cfg = Config::load_from(&p);
        assert_eq!(cfg.token, None);
        cfg.save_to(&p).unwrap();
        let bak = std::fs::read_to_string(d.join("config.json.bak")).unwrap();
        assert!(bak.contains("secret"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn external_theme_format_is_strict() {
        let json = r##"{
            "name":"Test",
            "background":"#000000",
            "text":"#111111",
            "accent":"#222222",
            "heart":"#333333",
            "error":"#444444",
            "sub":"#555555",
            "muted":"#666666",
            "border":"#777777",
            "selection":"#888888",
            "on_accent":"#999999"
        }"##;
        assert!(serde_json::from_str::<crate::app::ThemeDefinition>(json).is_ok());
        assert!(!super::valid_hex("#12345"));
        assert!(!super::valid_hex("#12345g"));
        assert!(super::valid_hex("#A1b2C3"));
        assert!(super::valid_background("transparent"));
        assert!(!super::valid_background("TRANSPARENT"));
        assert!(
            serde_json::from_str::<crate::app::ThemeDefinition>(
                &json.replace("\"name\":\"Test\"", "\"name\":\"Test\",\"extra\":true")
            )
            .is_err()
        );
    }

    #[test]
    fn only_valid_external_themes_are_loaded() {
        let d = temp_dir("themes");
        let valid = r##"{
            "name":"Valid",
            "background":"transparent", "text":"#111111", "accent":"#222222",
            "heart":"#333333", "error":"#444444", "sub":"#555555",
            "muted":"#666666", "border":"#777777", "selection":"#888888",
            "on_accent":"#999999"
        }"##;
        std::fs::write(d.join("valid.json"), valid).unwrap();
        std::fs::write(
            d.join("bad-color.json"),
            valid.replace("#111111", "#11111g"),
        )
        .unwrap();
        std::fs::write(
            d.join("extra-field.json"),
            valid.replace("\"name\":\"Valid\"", "\"name\":\"Valid\",\"extra\":true"),
        )
        .unwrap();
        let themes = super::load_themes_from(&d);
        assert_eq!(themes.len(), 1);
        assert_eq!(themes[0].id, "valid");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn theme_directory_is_created_when_missing() {
        let d = temp_dir("theme-directory");
        let themes_dir = d.join("themes");
        assert!(!themes_dir.exists());

        super::ensure_theme_dir_at(&themes_dir).unwrap();
        assert!(themes_dir.is_dir());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn save_is_private_and_follows_symlinks() {
        let d = temp_dir("save");
        let real = d.join("real.json");
        std::fs::write(&real, "{}").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o644)).unwrap();
        let link = d.join("config.json");
        std::os::unix::fs::symlink(&real, &link).unwrap();

        let cfg = Config {
            token: Some("t".into()),
            settings: Settings {
                volume: 120,
                ..Settings::default()
            },
            ..Config::default()
        };
        cfg.save_to(&link).unwrap();
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            std::fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let back = Config::load_from(&link);
        assert_eq!(
            (back.token.as_deref(), back.settings.volume),
            (Some("t"), 120)
        );
        assert!(!d.join("real.json.tmp").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod save_tests {
    use super::*;
    use std::time::{Duration, Instant};
    #[test]
    fn pending_scrobbles_are_private_and_survive_a_config_roundtrip() {
        let dir = std::env::temp_dir().join(format!("ymusic-outbox-{}", crate::api::random_uuid()));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("config.json");
        let cfg = Config {
            lastfm_queue: PendingScrobbles {
                account: "me".into(),
                tracks: vec![crate::api::lastfm::Scrobble {
                    artist: "a".into(),
                    track: "t".into(),
                    album: String::new(),
                    duration: 100,
                    timestamp: 1,
                }],
            },
            ..Config::default()
        };
        cfg.save_to(&path).unwrap();
        assert!(Config::load_from(&path).lastfm_queue == cfg.lastfm_queue);
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let malformed: Config =
            serde_json::from_str(r#"{"token":"t","lastfm_queue":"bad"}"#).unwrap();
        assert_eq!(malformed.token.as_deref(), Some("t"));
        assert!(malformed.lastfm_queue.tracks.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn remote_changes_are_saved_and_disk_failures_retry_without_new_input() {
        let mut cfg = Config::default();
        let mut app = crate::app::App::for_test();
        app.volume = f64::from(cfg.settings.volume);
        let run = crate::RunOnly {
            icons: None,
            output: None,
        };
        let now = Instant::now();
        let mut saving = SaveState::new(&cfg.settings);
        app.on_msg(crate::app::Msg::Remote(crate::media::Remote::Volume(25.)));
        app.on_msg(crate::app::Msg::Remote(crate::media::Remote::Repeat(
            crate::queue::Repeat::One,
        )));
        saving.observe(crate::settings_of(&app, &cfg.settings, run), 0, now);
        assert!(!saving.ready(now));
        assert!(saving.ready(now + Duration::from_secs(2)));
        assert!(
            saving
                .flush(
                    &mut cfg,
                    PendingScrobbles::default(),
                    PendingPodcastProgress::default(),
                    now + Duration::from_secs(2),
                    |_| anyhow::bail!("disk full")
                )
                .is_err()
        );
        assert_eq!(cfg.settings.volume, 70);
        saving.observe(
            crate::settings_of(&app, &cfg.settings, run),
            0,
            now + Duration::from_secs(3),
        );
        assert!(!saving.ready(now + Duration::from_secs(6)));
        assert!(saving.ready(now + Duration::from_secs(7)));
        saving
            .flush(
                &mut cfg,
                PendingScrobbles::default(),
                PendingPodcastProgress::default(),
                now + Duration::from_secs(7),
                |c| {
                    assert_eq!(c.settings.volume, 25);
                    assert_eq!(c.settings.repeat, crate::queue::Repeat::One);
                    Ok(())
                },
            )
            .unwrap();
        assert!(saving.wait(now + Duration::from_secs(8)).is_none());
    }
}
