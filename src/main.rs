mod app;
mod auth;
mod clipboard;
mod config;
mod effect;
mod export;
mod input;
mod keymap;
mod media;
mod network;
mod title;
mod ui;
mod ynison;

use ymusic_api as api;
use ymusic_core::{library, queue};
use ymusic_player as player;
use ymusic_player::eq;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use config::Config;
use ratatui::backend::Backend;
use ratatui::crossterm::event::{DisableBracketedPaste, EnableBracketedPaste};
use ratatui::crossterm::execute;
use std::io::IsTerminal;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[derive(Parser)]
#[command(
    name = "ymusic",
    version,
    about = "Яндекс Музыка в терминале: Моя волна, лайки, станции"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Cmd>,
    /// Сразу запустить Мою волну
    #[arg(short, long)]
    wave: bool,
    /// Сразу запустить станцию, например genre:rock, mood:calm, activity:workout
    #[arg(short, long, value_name = "ID")]
    station: Option<String>,
    /// Без иконок Nerd Font (если шрифт не установлен)
    #[arg(long)]
    no_icons: bool,
    /// На этот запуск использовать системный маршрут для обеих служб
    #[arg(long, global = true)]
    system_network: bool,
}

#[derive(Subcommand)]
enum Cmd {
    /// Войти в аккаунт (меню: через браузер или по токену)
    Login {
        /// Использовать готовый OAuth-токен
        #[arg(short, long, conflicts_with = "browser")]
        token: Option<String>,
        /// Сразу войти через окно браузера (токен подхватится автоматически)
        #[arg(short, long)]
        browser: bool,
    },
    /// Выйти (удалить сохранённый токен)
    Logout,
    /// Показать текущий аккаунт
    Whoami,
}

/// Locking that goes on after a panic in another thread holding the lock: the state under these
/// locks is updated in small steps, and one failed thread should not bring the rest down with a
/// second panic.
trait Lock<T> {
    fn locked(&self) -> std::sync::MutexGuard<'_, T>;
}

impl<T> Lock<T> for std::sync::Mutex<T> {
    fn locked(&self) -> std::sync::MutexGuard<'_, T> {
        self.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let mut cfg = Config::load();

    if matches!(cli.command, Some(Cmd::Logout)) {
        cfg.token = None;
        cfg.save()?;
        println!("Токен удалён.");
        warn_env_token();
        return Ok(());
    }

    let mut yandex_interface =
        interface(&cfg.settings.yandex_interface, cli.system_network).map(str::to_owned);
    let initial_token = match &cli.command {
        Some(Cmd::Login {
            token: Some(token), ..
        }) => Some((
            auth::parse_token(token).context("некорректный токен")?,
            true,
        )),
        Some(Cmd::Login { browser: true, .. }) => Some((auth::browser_login()?, true)),
        Some(Cmd::Login { .. }) => None,
        _ => config::env_str("TOKEN")
            .filter(|t| !t.is_empty())
            .or_else(|| cfg.token.clone())
            .map(|token| (token, false)),
    };
    let (token, api, account) = authorize(&mut cfg, initial_token, &mut yandex_interface)?;
    match cli.command {
        Some(Cmd::Login { .. }) => return Ok(()),
        Some(Cmd::Whoami) => {
            println!(
                "{} ({}) uid={} Плюс: {}",
                account.name,
                account.login,
                account.uid,
                if account.has_plus { "да" } else { "нет" }
            );
            return Ok(());
        }
        _ => {}
    }

    let (tx, rx) = mpsc::channel();
    // `YMUSIC_OUTPUT` applies to this run only, as `--no-icons` below.
    let output_env = config::env_str("OUTPUT").map(|o| app::Output::from_id(Some(&o)));
    let output = output_env.unwrap_or(cfg.settings.output);
    let options = player::Options {
        output: output.id(),
        alsa_device: config::env_str("ALSA_DEVICE"),
        tls: api::tls_config(),
        interface: yandex_interface.clone(),
    };
    let player = player::Player::spawn(tx.clone(), cfg.settings.volume, options)?;
    if cfg.settings.ynison_device_id.is_empty() {
        cfg.settings.ynison_device_id = api::random_uuid();
    }
    let mut ynison = ynison::Client::new(
        token.clone(),
        account.uid.clone(),
        cfg.settings.ynison_device_id.clone(),
        api.clone(),
        yandex_interface,
        tx.clone(),
    )?;
    let (remote, input_tx, signal_tx) = (tx.clone(), tx.clone(), tx.clone());
    let lastfm = api::lastfm::client(interface(
        &cfg.settings.lastfm_interface,
        cli.system_network,
    ))?;
    let mut runtime = effect::Runtime::new(player, tx, lastfm);
    let s = &cfg.settings;
    let mut app = app::App::new(api, account, s.volume);
    app.themes = config::load_themes();
    app.start();
    app.set_eq(eq::index(s.eq.id));
    app.set_crossfade(s.crossfade);
    app.set_art(s.art.unwrap_or(if cfg.covers {
        app::Art::Cover
    } else {
        app::Art::None
    }));
    app.finish_track = s.finish_track;
    app.podcast_all = s.podcast_all;
    app.set_background(s.podcast_background, s.podcast_speed);
    app.output = output;
    app.interfaces = network::interfaces();
    app.yandex_interface = s.yandex_interface.clone();
    app.lastfm_interface = s.lastfm_interface.clone();
    app.hide_account = s.hide_account;
    app.remaining_time = s.remaining_time;
    app.show_audio_info = s.show_audio_info;
    app.download_dir = s.download_dir.clone();
    app.ynison.autoplay = s.autoplay;
    app.set_ynison(s.ynison);
    if let Some(session) = &s.lastfm {
        app.lastfm = app::Lastfm::On(session.clone());
    }
    app.restore_scrobbles(cfg.lastfm_queue.clone());
    app.restore_podcast_progress(cfg.podcast_progress.clone());
    app.queue.set_repeat(s.repeat);
    // `--no-icons` and `YMUSIC_NO_ICONS` apply to this run only; the config keeps its value
    // unless icons are switched in the settings window.
    let no_icons = cli.no_icons || config::env("NO_ICONS").is_some();
    app.set_icons(s.icons && !no_icons);
    app.theme = if matches!(&s.theme, app::Theme::Custom(id) if !app.themes.iter().any(|theme| theme.id == *id))
    {
        app::Theme::Transparent
    } else {
        s.theme.clone()
    };
    let run = RunOnly {
        icons: no_icons.then_some(false),
        output: output_env,
    };
    app.quality = api::quality_index(s.quality.id);
    if let Some(id) = cli.station {
        app.start_station_id(&id);
    } else if cli.wave {
        app.start_station_id(api::MY_WAVE);
    }
    runtime.run(app.take_effects(), &app.task_api(), app.generation());

    // A changed window size and SIGTERM wake the loop: the screen is redrawn at once; SIGTERM ends
    // the loop like `q` (the sound stops, settings are saved). SIGHUP keeps its default action:
    // the sound stops with the process, and the settings are saved by then.
    {
        use signal_hook::consts::{SIGTERM, SIGWINCH};
        let mut signals = signal_hook::iterator::Signals::new([SIGWINCH, SIGTERM])?;
        std::thread::Builder::new()
            .name("signals".into())
            .spawn(move || {
                for signal in signals.forever() {
                    let _ = signal_tx.send(if signal == SIGTERM {
                        app::Msg::Terminate
                    } else {
                        app::Msg::Resized
                    });
                }
            })?;
    }

    let mut terminal = ratatui::init();
    // Pasted text arrives as one event instead of a stream of hotkeys.
    let _ = execute!(std::io::stdout(), EnableBracketedPaste);
    // Must run after entering the alternate screen and before reading events.
    use ratatui_image::picker::Picker;
    if std::env::var("KONSOLE_VERSION").is_ok_and(|version| !version.is_empty())
        && std::env::var_os("TMUX").is_none()
    {
        // ratatui-image skips the Sixel probe in Konsole. Ask for device attributes
        // before the picker sends its queries so it can parse the reply with the rest.
        use ratatui::crossterm::style::Print;
        let _ = execute!(std::io::stdout(), Print("\x1b[c"));
    }
    app.picker = Some(Picker::from_query_stdio().unwrap_or_else(|_| Picker::halfblocks()));
    // Keys are read here rather than by crossterm (it drops the physical key the terminal tells),
    // in a thread of their own: they come as messages like everything else.
    input::Reader::new().spawn(move |i| {
        let _ = input_tx.send(app::Msg::Input(i));
    });
    // A terminal that does not know a query may print part of it (Apple's Terminal shows the
    // kitty graphics one as text), and the first frame only writes cells that are not blank.
    clear_screen(&mut terminal)?;
    let mut kitty = false;
    let mut title = title::Title::start();
    // Media keys and desktop player widgets; their commands come back as messages.
    let mut media = media::Media::start(move |r| {
        let _ = remote.send(app::Msg::Remote(r));
    });
    let res = (|| -> Result<()> {
        // Redraw only when something changed: at once on input and messages, otherwise at
        // 12.5 fps while the spectrum moves, 5 fps while something animates and 1 fps when idle.
        // In between the loop sleeps until a message comes.
        let truecolor = ui::truecolor();
        let mut dirty = true;
        let mut last_draw = Instant::now();
        let mut saving = config::SaveState::new(&cfg.settings);
        let mut save_error = None;
        while !app.quit {
            if std::mem::take(&mut app.clear_images) {
                delete_images(app.picker.as_ref());
                // Full redraw: the screen is erased, which also removes sixel images.
                clear_screen(&mut terminal)?;
                dirty = true;
            }
            let frame = Duration::from_millis(match () {
                _ if app.spectrum_moving() => 80,
                _ if app.is_animating() => 200,
                _ => 1000,
            });
            title.set(&app.window_title());
            if dirty || last_draw.elapsed() >= frame {
                terminal.draw(|f| {
                    ui::draw(f, &mut app);
                    if !truecolor {
                        ui::to_256(f.buffer_mut());
                    }
                })?;
                last_draw = Instant::now();
                dirty = false;
            }
            // Until the next frame, or the moment to save changed settings.
            let mut wait = frame.saturating_sub(last_draw.elapsed());
            if let Some(until_save) = saving.wait(Instant::now()) {
                wait = wait.min(until_save);
            }
            // On macOS «Исполняется» delivers its commands on this thread's run loop, which
            // `media.sync` turns: it must come round often.
            #[cfg(target_os = "macos")]
            let wait = wait.min(Duration::from_millis(50));
            let first = match rx.recv_timeout(wait) {
                Ok(m) => Some(m),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            };
            for m in first.into_iter().chain(rx.try_iter()) {
                match m {
                    app::Msg::Input(input::Input::KittyProtocol) => {
                        if !std::mem::replace(&mut kitty, true) {
                            input::kitty_on();
                        }
                    }
                    app::Msg::Input(i) => {
                        dirty = true;
                        match i {
                            input::Input::Key(k) => app.on_key(k),
                            input::Input::Paste(s) => app.on_paste(&s),
                            input::Input::KittyProtocol => {}
                        }
                    }
                    app::Msg::Resized => {
                        app.on_resize();
                        dirty = true;
                    }
                    app::Msg::Terminate => app.quit = true,
                    m => {
                        // Playback position is shown by the regular animation frames.
                        dirty |= !matches!(m, app::Msg::Player(player::PlayerEvent::TimePos(_)));
                        app.on_msg(m);
                    }
                }
            }
            app.tick();
            if ynison.due(app.ynison.enabled, app.ynison.epoch) || !app.ynison.commands.is_empty() {
                ynison.update(app.ynison_desired());
            }
            for command in std::mem::take(&mut app.ynison.commands) {
                if !ynison.command(command) {
                    app.set_error("Ynison: очередь команд занята");
                    dirty = true;
                }
            }
            let now = Instant::now();
            saving.observe(
                settings_of(&app, &cfg.settings, run),
                app.scrobbles_revision()
                    .wrapping_add(app.podcast_progress_revision()),
                now,
            );
            if saving.ready(now) {
                match saving.flush(
                    &mut cfg,
                    app.pending_scrobbles(),
                    app.pending_podcast_progress(),
                    now,
                    Config::save,
                ) {
                    Ok(()) => save_error = None,
                    Err(e) => {
                        let message = format!("Не удалось сохранить настройки: {e:#}");
                        if save_error.as_ref() != Some(&message) {
                            app.set_error(&message);
                            save_error = Some(message);
                            dirty = true;
                        }
                    }
                }
            }
            // What the keys and messages above asked for.
            runtime.run(app.take_effects(), &app.task_api(), app.generation());
            let (state, position) = app.media_state();
            media.sync(state, position);
        }
        Ok(())
    })();
    if kitty {
        input::kitty_off();
    }
    let _ = execute!(std::io::stdout(), DisableBracketedPaste);
    title.restore();
    ratatui::restore();

    ynison.finish(app.ynison_desired());

    // Keep the last checkpoint before stopping output. Unsent progress remains durable below.
    app.capture_podcast_progress();
    runtime.player.apply(player::PlayerCmd::Stop);
    let history = app.quit_play();
    let pending = app.pending_podcast_progress();
    if history.is_some() || !pending.items.is_empty() {
        let (done_tx, done_rx) = mpsc::channel();
        if let Some(report) = history {
            let api = app.api.clone();
            let done_tx = done_tx.clone();
            std::thread::spawn(move || {
                let _ = api.send_play(&report);
                let _ = done_tx.send(None);
            });
        }
        if !pending.items.is_empty() {
            let api = app.api.clone();
            let done_tx = done_tx.clone();
            std::thread::spawn(move || {
                for report in pending.items {
                    let result = api
                        .podcast_save_progress(&report)
                        .map_err(|e| api::ApiError::from_anyhow(&e));
                    if done_tx.send(Some((report, result))).is_err() {
                        break;
                    }
                }
            });
        }
        drop(done_tx);
        let until = Instant::now() + Duration::from_secs(2);
        while let Ok(result) = done_rx.recv_timeout(until.saturating_duration_since(Instant::now()))
        {
            if let Some((report, result)) = result {
                app.podcast_progress_saved(&report, result);
            }
        }
    }

    cfg.settings = settings_of(&app, &cfg.settings, run);
    cfg.lastfm_queue = app.pending_scrobbles();
    cfg.podcast_progress = app.pending_podcast_progress();
    if app.logout {
        cfg.token = None;
    }
    let saved = cfg
        .save()
        .context("не удалось сохранить настройки при выходе");
    if app.logout && res.is_ok() && saved.is_ok() {
        println!("Вы вышли из аккаунта. Войти снова: ymusic login");
        warn_env_token();
    }
    if let Err(e) = saved {
        if res.is_ok() {
            return Err(e);
        }
        eprintln!("{e:#}");
    }
    match app.exit_error.take() {
        Some(e) if res.is_ok() => Err(anyhow::anyhow!(e)),
        _ => res,
    }
}

/// Clears the fullscreen viewport without asking for the cursor position on stdin.
fn clear_screen(terminal: &mut ratatui::DefaultTerminal) -> std::io::Result<()> {
    terminal.backend_mut().clear()?;
    terminal.current_buffer_mut().reset();
    terminal.swap_buffers();
    Ok(())
}

/// Removes the images from the terminal: with the kitty protocol an image stays on screen until it
/// is deleted, even when the text under it is redrawn.
fn delete_images(picker: Option<&ratatui_image::picker::Picker>) {
    use ratatui_image::picker::ProtocolType;
    use std::io::Write;
    if picker.is_none_or(|p| p.protocol_type() != ProtocolType::Kitty) {
        return;
    }
    let cmd = "\x1b_Ga=d,d=A\x1b\\";
    let mut out = std::io::stdout();
    let _ = if std::env::var_os("TMUX").is_some() {
        // Through tmux passthrough: ESC inside is doubled.
        write!(out, "\x1bPtmux;{}\x1b\\", cmd.replace('\x1b', "\x1b\x1b"))
    } else {
        out.write_all(cmd.as_bytes())
    };
    let _ = out.flush();
}

/// Values the command line or the environment set for this run only (`--no-icons`,
/// `YMUSIC_OUTPUT`): while the program keeps them, the config keeps its own.
#[derive(Clone, Copy)]
struct RunOnly {
    icons: Option<bool>,
    output: Option<app::Output>,
}

/// The value to save: the program's, unless it is still the one set for this run only.
fn own<T: PartialEq>(now: T, run_only: Option<T>, saved: T) -> T {
    if run_only.is_some_and(|r| r == now) {
        saved
    } else {
        now
    }
}

/// The settings as they are in the program now.
fn settings_of(app: &app::App, saved: &config::Settings, run: RunOnly) -> config::Settings {
    config::Settings {
        volume: app.save_volume(),
        icons: own(app.icons, run.icons, saved.icons),
        theme: app.theme.clone(),
        art: Some(app.art),
        eq: &eq::PRESETS[app.eq],
        quality: &api::QUALITIES[app.quality],
        crossfade: app.crossfade,
        finish_track: app.finish_track,
        podcast_all: app.podcast_all,
        podcast_background: app.podcast_background,
        podcast_speed: app.podcast_speed,
        repeat: app.queue.repeat(),
        web_api: app.api.web,
        yandex_interface: app.yandex_interface.clone(),
        lastfm_interface: app.lastfm_interface.clone(),
        output: own(app.output, run.output, saved.output),
        hide_account: app.hide_account,
        remaining_time: app.remaining_time,
        show_audio_info: app.show_audio_info,
        download_dir: app.download_dir.clone(),
        ynison: app.ynison.enabled,
        autoplay: app.ynison.autoplay,
        ynison_device_id: saved.ynison_device_id.clone(),
        lastfm: app.lastfm_session().cloned(),
    }
}

/// Logout removes only the saved token: one from the environment keeps working.
fn warn_env_token() {
    if config::env_str("TOKEN").is_some_and(|t| !t.is_empty()) {
        println!("Задан YMUSIC_TOKEN: пока переменная есть, программа входит с этим токеном.");
    }
}

fn interface(saved: &Option<String>, system_network: bool) -> Option<&str> {
    if system_network {
        None
    } else {
        saved.as_deref().filter(|name| !name.is_empty())
    }
}

fn authorize(
    cfg: &mut Config,
    mut candidate: Option<(String, bool)>,
    route: &mut Option<String>,
) -> Result<(String, api::Api, api::Account)> {
    let interactive = std::io::stdin().is_terminal();
    let mut try_connect = candidate.is_some();
    let mut route_changed = false;
    loop {
        if try_connect && let Some((token, save)) = candidate.as_ref() {
            let mut api = api::Api::new(token, route.as_deref())?;
            api.web = cfg.settings.web_api;
            match api.account_status() {
                Ok(account) => {
                    if *save {
                        cfg.token = Some(token.clone());
                    }
                    if route_changed {
                        cfg.settings.yandex_interface = route.clone();
                    }
                    if *save || route_changed {
                        cfg.save()?;
                    }
                    if *save {
                        println!(
                            "\n  ✓ Вход выполнен: {} ({}){}\n  Токен сохранён в {}",
                            account.name,
                            account.login,
                            if account.has_plus {
                                " · Плюс"
                            } else {
                                " · без Плюса (только 30-секундные превью)"
                            },
                            config::path().display(),
                        );
                    }
                    return Ok((token.clone(), api, account));
                }
                Err(error) => {
                    let kind = api::ApiError::from_anyhow(&error);
                    let error = error.context(format!(
                        "не удалось подключиться к Яндекс Музыке ({})",
                        route.as_deref().unwrap_or("Системный маршрут"),
                    ));
                    if !interactive || !(kind.is_network() || kind.is_unauthorized()) {
                        return Err(error);
                    }
                    eprintln!("  {error:#}");
                }
            }
        }

        try_connect = match auth::login_menu(route.as_deref(), candidate.is_some())? {
            auth::LoginAction::Retry => true,
            auth::LoginAction::Token(token) => {
                candidate = Some((token, true));
                true
            }
            auth::LoginAction::Interface => {
                if let Some(selected) = auth::choose_interface()? {
                    *route = selected;
                    route_changed = true;
                    candidate.is_some()
                } else {
                    false
                }
            }
        };
    }
}
