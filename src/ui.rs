//! Rendering.

use crate::api::Track;
use crate::app::{
    App, Art, Lastfm, Modal, PodcastSection, Repeat, Setting, Source, StationRow, Tab, Theme,
};
use crate::keymap::{self, Action, Action as A, Section};
use ratatui::Frame;
use ratatui::buffer::{Buffer, CellDiffOption};
use ratatui::layout::{Alignment, Constraint, Flex, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Cell, Clear, HighlightSpacing, List, ListItem, Padding, Paragraph,
    Row, Table, TableState, Wrap,
};
use ratatui_image::{FilterType, Resize, StatefulImage};
use std::num::NonZeroU16;

// ---------------------------------------------------------------- theme

#[derive(Clone, Copy)]
struct Palette {
    background: Color,
    text: Color,
    accent: Color,
    heart: Color,
    error: Color,
    sub: Color,
    muted: Color,
    border: Color,
    selection: Color,
    on_accent: Color,
}

impl Palette {
    fn for_theme(theme: &Theme) -> Self {
        match theme {
            Theme::Transparent => Self {
                background: Color::Reset,
                text: Color::Reset,
                muted: Color::Rgb(98, 98, 116),
                border: Color::Rgb(62, 62, 78),
                accent: Color::Rgb(255, 219, 77),
                heart: Color::Rgb(255, 77, 106),
                error: Color::Rgb(255, 99, 99),
                sub: Color::Rgb(160, 160, 176),
                selection: Color::Rgb(42, 42, 56),
                on_accent: Color::Rgb(20, 20, 24),
            },
            Theme::Custom(_) => Self::for_theme(&Theme::Transparent),
        }
    }

    fn for_app(app: &App) -> Self {
        let Theme::Custom(id) = &app.theme else {
            return Self::for_theme(&app.theme);
        };
        let Some(theme) = app.themes.iter().find(|theme| theme.id == *id) else {
            return Self::for_theme(&Theme::Transparent);
        };
        let fallback = Self::for_theme(&Theme::Transparent);
        Self {
            background: color(&theme.background, fallback.background),
            text: color(&theme.text, fallback.text),
            accent: color(&theme.accent, fallback.accent),
            heart: color(&theme.heart, fallback.heart),
            error: color(&theme.error, fallback.error),
            sub: color(&theme.sub, fallback.sub),
            muted: color(&theme.muted, fallback.muted),
            border: color(&theme.border, fallback.border),
            selection: color(&theme.selection, fallback.selection),
            on_accent: color(&theme.on_accent, fallback.on_accent),
        }
    }

    fn surface(self) -> Style {
        Style::new().fg(self.text).bg(self.background)
    }
}

fn color(value: &str, fallback: Color) -> Color {
    if value == "transparent" {
        return Color::Reset;
    }
    let Some(hex) = value.strip_prefix('#') else {
        return fallback;
    };
    if hex.len() != 6 {
        return fallback;
    }
    let Ok(red) = u8::from_str_radix(&hex[0..2], 16) else {
        return fallback;
    };
    let Ok(green) = u8::from_str_radix(&hex[2..4], 16) else {
        return fallback;
    };
    let Ok(blue) = u8::from_str_radix(&hex[4..6], 16) else {
        return fallback;
    };
    Color::Rgb(red, green, blue)
}

// ---------------------------------------------------------------- icons

pub struct Icons {
    logo: &'static str,
    wave: &'static str,
    stations: &'static str,
    liked: &'static str,
    search: &'static str,
    play: &'static str,
    pause: &'static str,
    next: &'static str,
    prev: &'static str,
    heart: &'static str,
    vol_hi: &'static str,
    vol_mid: &'static str,
    vol_lo: &'static str,
    vol_off: &'static str,
    album: &'static str,
    user: &'static str,
    plus: &'static str,
    note: &'static str,
    info: &'static str,
    settings: &'static str,
    error: &'static str,
    keys: &'static str,
    genre: &'static str,
    mood: &'static str,
    activity: &'static str,
    epoch: &'static str,
    other: &'static str,
    clock: &'static str,
    queue: &'static str,
    link: &'static str,
    repeat: &'static str,
    repeat_one: &'static str,
}

/// JetBrainsMono Nerd Font (Material Design icons).
const NERD: Icons = Icons {
    logo: "󰝚",
    wave: "󱑽",
    stations: "󰐹",
    liked: "󰋑",
    search: "󰍉",
    play: "󰐊",
    pause: "󰏤",
    next: "󰒭",
    prev: "󰒮",
    heart: "󰋑",
    vol_hi: "󰕾",
    vol_mid: "󰖀",
    vol_lo: "󰕿",
    vol_off: "󰖁",
    album: "󰀥",
    user: "󰀉",
    plus: "󰆥",
    note: "󰎇",
    info: "󰋽",
    settings: "󰒓",
    error: "󰗖",
    keys: "󰌌",
    genre: "󰋄",
    mood: "󰇵",
    activity: "󰜎",
    epoch: "󰃰",
    other: "󰐹",
    clock: "󰅐",
    queue: "󰲸",
    link: "󰌹",
    repeat: "󰑖",
    repeat_one: "󰑘",
};

/// Fallback for terminals without a Nerd Font.
const PLAIN: Icons = Icons {
    logo: "♫",
    wave: "≋",
    stations: "◉",
    liked: "♥",
    search: "⌕",
    play: "▶",
    pause: "‖",
    next: "»",
    prev: "«",
    heart: "♥",
    vol_hi: "◢",
    vol_mid: "◢",
    vol_lo: "◢",
    vol_off: "×",
    album: "◎",
    user: "@",
    plus: "✦",
    note: "♪",
    info: "•",
    settings: "⚙",
    error: "!",
    keys: "⌨",
    genre: "♪",
    mood: "☺",
    activity: "⚑",
    epoch: "◷",
    other: "◉",
    clock: "◷",
    queue: "≡",
    link: "↗",
    repeat: "↻",
    repeat_one: "↻1",
};

/// Nerd Font icons or plain Unicode symbols, as the app is set (switched in the settings window).
fn ic(app: &App) -> &'static Icons {
    if app.icons { &NERD } else { &PLAIN }
}

// ---------------------------------------------------------------- helpers

fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn equalizer(tick: u64) -> &'static str {
    const FRAMES: [&str; 6] = ["▁▃▅", "▂▅▃", "▃▂▆", "▅▁▄", "▆▃▂", "▄▆▁"];
    FRAMES[tick as usize % FRAMES.len()]
}

fn spinner(tick: u64) -> &'static str {
    const FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
    FRAMES[tick as usize % FRAMES.len()]
}

fn panel<'a>(palette: Palette, icon: &'a str, title: impl Into<String>) -> Block<'a> {
    Block::bordered()
        .style(palette.surface())
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(palette.border))
        .title(Line::from(vec![
            Span::raw(" "),
            Span::styled(icon, Style::new().fg(palette.accent)),
            Span::styled(
                format!(" {} ", title.into()),
                Style::new().fg(palette.text).bold(),
            ),
        ]))
        .padding(Padding::horizontal(1))
}

fn key_hint(palette: Palette, k: &str, d: &str) -> [Span<'static>; 2] {
    [
        Span::styled(k.to_string(), Style::new().fg(palette.accent).bold()),
        Span::styled(format!(" {d}   "), Style::new().fg(palette.muted)),
    ]
}

// ---------------------------------------------------------------- root

pub fn draw(f: &mut Frame, app: &mut App) {
    let palette = Palette::for_app(app);
    let area = f.area();
    f.buffer_mut().set_style(area, palette.surface());
    app.tick = app.tick.wrapping_add(1);
    let [top, _, body, player, hints] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(6),
        Constraint::Length(3),
        Constraint::Length(1),
    ])
    .areas(f.area());

    draw_header(f, app, top);

    let content = if body.width >= 100 {
        let [side, main] = Layout::horizontal([Constraint::Length(34), Constraint::Min(40)])
            .spacing(1)
            .areas(body);
        draw_now_playing(f, app, side);
        main
    } else {
        body
    };
    match app.tab {
        Tab::Wave => draw_wave(f, app, content),
        Tab::Stations => draw_stations(f, app, content),
        Tab::Liked => draw_liked(f, app, content),
        Tab::Search => draw_search(f, app, content),
        Tab::Playlists => draw_playlists(f, app, content),
        Tab::Podcasts => draw_podcasts(f, app, content),
    }
    draw_player(f, app, player);
    draw_hints(f, app, hints);
    draw_podcast_description(f, app);
    if app.show_help {
        draw_help(f, app);
    }
    if app.show_about {
        draw_about(palette, f, ic(app));
    }
    draw_modal(f, app);
}

fn draw_header(f: &mut Frame, app: &App, area: Rect) {
    let palette = Palette::for_app(app);
    let i = ic(app);
    let tabs = [
        (i.wave, "Волна"),
        (i.stations, "Станции"),
        (i.liked, "Мне нравится"),
        (i.search, "Поиск"),
        (i.queue, "Плейлисты"),
        (i.info, "Подкасты"),
    ];
    let mut spans = vec![Span::styled(
        format!(" {} ", i.logo),
        Style::new().fg(palette.on_accent).bg(palette.accent).bold(),
    )];
    if area.width >= 76 {
        spans.push(Span::styled(
            " ymusic  ",
            Style::new().fg(palette.accent).bold(),
        ));
    }
    let compact = area.width < 130;
    for (n, (icon, name)) in tabs.iter().enumerate() {
        if n == app.tab.index() {
            spans.push(Span::styled(
                format!(" {} {name} ", n + 1),
                Style::new().fg(palette.on_accent).bg(palette.accent).bold(),
            ));
        } else {
            spans.push(Span::styled(
                format!(" {}", n + 1),
                Style::new().fg(palette.muted),
            ));
            let label = if area.width < 76 {
                String::new()
            } else if compact {
                format!(" {icon} ")
            } else {
                format!(" {icon} {name} ")
            };
            spans.push(Span::styled(label, Style::new().fg(palette.sub)));
        }
        spans.push(Span::raw(" "));
    }
    if app.hide_account || area.width < 100 {
        f.render_widget(Paragraph::new(Line::from(spans)), area);
        return;
    }
    let who = if app.account.login.is_empty() {
        app.account.name.clone()
    } else {
        app.account.login.clone()
    };
    let mut right = vec![Span::styled(
        format!("{} {who}", i.user),
        Style::new().fg(palette.sub),
    )];
    if app.account.has_plus {
        let plus = if compact {
            format!("  {} ", i.plus)
        } else {
            format!("  {} Плюс ", i.plus)
        };
        right.push(Span::styled(plus, Style::new().fg(palette.accent).bold()));
    }
    let right = Line::from(right);
    let [l, r] = Layout::horizontal([
        Constraint::Min(10),
        Constraint::Length(right.width() as u16 + 1),
    ])
    .areas(area);
    f.render_widget(Paragraph::new(Line::from(spans)), l);
    f.render_widget(Paragraph::new(right).alignment(Alignment::Right), r);
}

// ---------------------------------------------------------------- now playing card

fn hsl(h: f64, s: f64, l: f64) -> (f64, f64, f64) {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    (r + m, g + m, b + m)
}

/// Generative "cover art": a diagonal gradient seeded by the album id, drawn with half blocks.
fn draw_cover(buf: &mut Buffer, area: Rect, seed: &str, note: &str) {
    let h = seed.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |a, b| {
        (a ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
    });
    let hue1 = (h % 360) as f64;
    let hue2 = hue1 + 40.0 + ((h >> 12) % 100) as f64;
    let c1 = hsl(hue1, 0.65, 0.55);
    let c2 = hsl(hue2, 0.70, 0.22);
    let (w, hh) = (
        f64::from(area.width.max(1)),
        f64::from(area.height.max(1) * 2),
    );
    let color = |x: u16, py: u16| {
        let t = ((f64::from(x) / w) * 0.55 + (f64::from(py) / hh) * 0.45).clamp(0.0, 1.0);
        let mix = |a: f64, b: f64| ((a + (b - a) * t) * 255.0) as u8;
        Color::Rgb(mix(c1.0, c2.0), mix(c1.1, c2.1), mix(c1.2, c2.2))
    };
    for y in 0..area.height {
        for x in 0..area.width {
            if let Some(cell) = buf.cell_mut((area.x + x, area.y + y)) {
                cell.set_symbol("▀")
                    .set_fg(color(x, y * 2))
                    .set_bg(color(x, y * 2 + 1));
            }
        }
    }
    let (cx, cy) = (area.width / 2, area.height / 2);
    if let Some(cell) = buf.cell_mut((area.x + cx, area.y + cy)) {
        cell.set_symbol(note)
            .set_fg(Color::Rgb(255, 255, 255))
            .set_bg(color(cx, cy * 2));
    }
}

fn draw_now_playing(f: &mut Frame, app: &mut App, area: Rect) {
    let palette = Palette::for_app(app);
    let i = ic(app);
    let block = panel(palette, i.note, "Сейчас играет");
    let inner = block.inner(area);
    f.render_widget(block, area);
    if app.current().is_none() {
        let lines = vec![
            Line::from(""),
            Line::from(Span::styled(
                "Ничего не играет",
                Style::new().fg(palette.sub),
            )),
            Line::from(""),
            Line::from(key_hint(palette, "w", "Моя волна").to_vec()),
            Line::from(key_hint(palette, "2", "станции").to_vec()),
        ];
        f.render_widget(Paragraph::new(lines).alignment(Alignment::Center), inner);
        return;
    }

    let info = match app.art {
        Art::None => inner,
        art => {
            let (art_area, info) = art_layout(app, inner);
            if art_area.height >= 3 {
                if art == Art::Spectrum {
                    draw_spectrum(palette, f.buffer_mut(), art_area, &app.spectrum);
                } else {
                    draw_now_cover(f, app, art_area);
                }
            }
            info
        }
    };
    let Some(t) = app.current() else { return };

    let mut lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            t.title.as_str(),
            Style::new().fg(palette.text).bold(),
        )),
        Line::from(Span::styled(
            t.artists.as_str(),
            Style::new().fg(palette.sub),
        )),
    ];
    if !t.album.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("{} {}", i.album, t.album),
            Style::new().fg(palette.muted),
        )));
    }
    lines.push(Line::from(""));
    let src = app.source_name();
    if !src.is_empty() {
        let icon = if app.queue.is_wave() { i.wave } else { i.queue };
        lines.push(Line::from(Span::styled(
            format!("{icon} {src}"),
            Style::new().fg(palette.accent),
        )));
    }
    if t.is_podcast() {
        lines.push(Line::from(Span::styled(
            podcast_progress(t),
            Style::new().fg(palette.sub),
        )));
    }
    if t.is_music() || t.is_podcast() {
        if app.is_liked(t) {
            let label = if t.is_podcast() {
                "Выпуск понравился"
            } else {
                "В «Мне нравится»"
            };
            lines.push(Line::from(Span::styled(
                format!("{} {label}", i.heart),
                Style::new().fg(palette.heart),
            )));
        } else {
            lines.push(Line::from(vec![
                Span::styled("l", Style::new().fg(palette.accent).bold()),
                Span::styled(
                    if t.is_podcast() {
                        " — лайк выпуску"
                    } else {
                        " — добавить в любимые"
                    },
                    Style::new().fg(palette.muted),
                ),
            ]));
        }
    }
    f.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true }),
        info,
    );
}

/// Square at the top of «Сейчас играет» for the cover or the spectrum, and the area left for the
/// track info below it.
fn art_layout(app: &App, inner: Rect) -> (Rect, Rect) {
    // Square: cell aspect ratio comes from the terminal font size.
    let (fw, fh) = app.picker.as_ref().map_or((1, 2), |p| {
        let size = p.font_size();
        (size.width, size.height)
    });
    let ratio = f64::from(fh.max(1)) / f64::from(fw.max(1));
    let mut cover_h = (inner.height * 45 / 100).min(inner.height.saturating_sub(9));
    let mut cover_w = (f64::from(cover_h) * ratio).round() as u16;
    if cover_w > inner.width {
        cover_w = inner.width;
        cover_h = (f64::from(cover_w) / ratio).round() as u16;
    }
    let [_, cover_area, info] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(cover_h),
        Constraint::Min(0),
    ])
    .areas(inner);
    let [cover_area] = Layout::horizontal([Constraint::Length(cover_w)])
        .flex(Flex::Center)
        .areas(cover_area);
    (cover_area, info)
}

fn draw_now_cover(f: &mut Frame, app: &mut App, area: Rect) {
    if let Some(proto) = app.current_cover() {
        f.render_stateful_widget(
            StatefulImage::default().resize(Resize::Scale(Some(FilterType::Triangle))),
            area,
            proto,
        );
    } else if let Some(t) = app.current() {
        // Placeholder while the cover is loading (or when there is none).
        draw_cover(
            f.buffer_mut(),
            area,
            t.album_id.as_deref().unwrap_or(&t.id),
            ic(app).note,
        );
    }
}

/// Spectrum bars (`levels`: 0..1, low to high frequencies) across `area`, with gaps between
/// them when there is room; heights in eighths of a cell, colored from the accent to the heart.
fn draw_spectrum(palette: Palette, buf: &mut Buffer, area: Rect, levels: &[f32]) {
    const EIGHTHS: [&str; 9] = [" ", "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
    let n = levels.len() as u16;
    if n == 0 || area.width == 0 {
        return;
    }
    // Column → bar: bars are as wide as fits, a one-column gap after each if they are 2+ wide.
    let bar_w = (area.width / n).max(1);
    let gap = u16::from(bar_w >= 2);
    let used = n.min(area.width) * bar_w;
    let left = area.x + (area.width.saturating_sub(used)) / 2;
    let mix = |t: f32| {
        let (a, b) = (rgb(palette.accent), rgb(palette.heart));
        let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t) as u8;
        Color::Rgb(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2))
    };
    let h = area.height;
    for (i, &level) in levels.iter().enumerate().take(usize::from(area.width)) {
        let eighths = (level.clamp(0.0, 1.0) * f32::from(h) * 8.0).round() as u16;
        let x0 = left + i as u16 * bar_w;
        for row in 0..h {
            // Row 0 is the bottom one.
            let filled = eighths.saturating_sub(row * 8).min(8);
            if filled == 0 {
                continue;
            }
            let color = mix(f32::from(row) / f32::from(h.max(2) - 1));
            for x in x0..x0 + bar_w - gap {
                if let Some(cell) = buf.cell_mut((x, area.y + h - 1 - row)) {
                    cell.set_symbol(EIGHTHS[usize::from(filled)]).set_fg(color);
                }
            }
        }
    }
}

fn rgb(c: Color) -> (u8, u8, u8) {
    match c {
        Color::Rgb(r, g, b) => (r, g, b),
        _ => (255, 255, 255),
    }
}

/// Whether the terminal takes 24-bit colours. Apple's Terminal (at least up to macOS 12) reads
/// `38;2;r;g;b` as separate attributes and shows basic colours, but has the 256-colour palette.
pub fn truecolor() -> bool {
    let colorterm = std::env::var("COLORTERM").unwrap_or_default();
    matches!(colorterm.as_str(), "truecolor" | "24bit")
        || std::env::var("TERM_PROGRAM").as_deref() != Ok("Apple_Terminal")
}

/// Replaces the 24-bit colours of a drawn frame (cover halfblocks included) with the nearest of
/// the 256-colour palette.
pub fn to_256(buf: &mut Buffer) {
    for cell in &mut buf.content {
        if let Color::Rgb(r, g, b) = cell.fg {
            cell.fg = Color::Indexed(indexed(r, g, b));
        }
        if let Color::Rgb(r, g, b) = cell.bg {
            cell.bg = Color::Indexed(indexed(r, g, b));
        }
    }
}

/// The nearest xterm palette entry: the 6×6×6 cube (16–231) or the grey ramp (232–255).
fn indexed(r: u8, g: u8, b: u8) -> u8 {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let level = |v: u8| (0..6).min_by_key(|&i| LEVELS[i].abs_diff(v)).unwrap_or(0);
    let dist = |(x, y, z): (u8, u8, u8)| {
        [(x, r), (y, g), (z, b)]
            .iter()
            .map(|&(a, c)| u32::from(a.abs_diff(c)).pow(2))
            .sum::<u32>()
    };
    let (ri, gi, bi) = (level(r), level(g), level(b));
    let cube = (LEVELS[ri], LEVELS[gi], LEVELS[bi]);
    let avg = (u16::from(r) + u16::from(g) + u16::from(b)) / 3;
    let step = (avg.saturating_sub(3) / 10).min(23) as u8;
    let grey = 8 + 10 * step;
    if dist((grey, grey, grey)) < dist(cube) {
        232 + step
    } else {
        16 + 36 * ri as u8 + 6 * gi as u8 + bi as u8
    }
}

// ---------------------------------------------------------------- track tables

/// Renders a track table building only the visible rows (lists can hold thousands of tracks).
#[allow(clippy::too_many_arguments)]
fn render_tracks(
    f: &mut Frame,
    area: Rect,
    app: &App,
    tracks: &[Track],
    state: &mut TableState,
    playing: Option<usize>,
    history: bool,
    block: Block,
) {
    // Inner height minus header and its margin.
    let visible = (block.inner(area).height.saturating_sub(2) as usize).max(1);
    let sel = state.selected().filter(|&s| s < tracks.len());
    let mut off = state.offset();
    if let Some(s) = sel {
        if s < off {
            off = s;
        } else if s >= off + visible {
            off = s + 1 - visible;
        }
    }
    off = off.min(tracks.len().saturating_sub(visible));
    *state.offset_mut() = off;
    let end = (off + visible).min(tracks.len());
    let table = track_table(app, &tracks[off..end], off, playing, history).block(block);
    let mut window = TableState::default().with_selected(sel.map(|s| s - off));
    f.render_stateful_widget(table, area, &mut window);
}

fn track_table<'a>(
    app: &App,
    tracks: &'a [Track],
    base: usize,
    playing: Option<usize>,
    history: bool,
) -> Table<'a> {
    let palette = Palette::for_app(app);
    let i = ic(app);
    let rows: Vec<Row> = tracks
        .iter()
        .enumerate()
        .map(|(n, t)| {
            let n = n + base;
            let is_playing = playing == Some(n);
            let num = if is_playing {
                let s = if app.loading_track {
                    spinner(app.tick)
                } else if app.paused {
                    i.pause
                } else {
                    equalizer(app.tick)
                };
                Span::styled(s, Style::new().fg(palette.accent).bold())
            } else {
                Span::styled(format!("{}", n + 1), Style::new().fg(palette.muted))
            };
            let heart = if app.is_liked(t) {
                Span::styled(format!("{} ", i.heart), Style::new().fg(palette.heart))
            } else {
                Span::raw("  ")
            };
            let past = history && playing.is_some_and(|p| n < p);
            let (title_style, artist_style) = if !t.available {
                (
                    Style::new().fg(palette.muted).crossed_out(),
                    Style::new().fg(palette.muted),
                )
            } else if is_playing {
                (
                    Style::new().fg(palette.accent).bold(),
                    Style::new().fg(palette.accent),
                )
            } else if past {
                (Style::new().fg(palette.sub), Style::new().fg(palette.muted))
            } else {
                (Style::new().fg(palette.text), Style::new().fg(palette.sub))
            };
            Row::new(vec![
                Cell::from(Line::from(num).alignment(Alignment::Right)),
                Cell::from(Line::from(vec![
                    heart,
                    Span::styled(t.title.as_str(), title_style),
                ])),
                Cell::from(Span::styled(t.artists.as_str(), artist_style)),
                Cell::from(
                    Line::from(Span::styled(
                        fmt_time(t.duration_ms as f64 / 1000.0),
                        Style::new().fg(palette.muted),
                    ))
                    .alignment(Alignment::Right),
                ),
            ])
        })
        .collect();
    let header = Row::new(vec![
        Cell::from(Line::from("#").alignment(Alignment::Right)),
        Cell::from("  Название"),
        Cell::from("Исполнитель"),
        Cell::from(Line::from(i.clock).alignment(Alignment::Right)),
    ])
    .style(Style::new().fg(palette.muted))
    .bottom_margin(1);
    Table::new(
        rows,
        [
            Constraint::Length(4),
            Constraint::Fill(3),
            Constraint::Fill(2),
            Constraint::Length(6),
        ],
    )
    .header(header)
    .column_spacing(2)
    .row_highlight_style(
        Style::new()
            .bg(palette.selection)
            .add_modifier(Modifier::BOLD),
    )
    .highlight_symbol(Line::from(Span::styled(
        "▌",
        Style::new().fg(palette.accent),
    )))
    .highlight_spacing(HighlightSpacing::Always)
}

fn draw_wave(f: &mut Frame, app: &mut App, area: Rect) {
    let palette = Palette::for_app(app);
    let i = ic(app);
    if app.queue.is_empty() {
        let block = panel(palette, i.wave, "Моя волна");
        let inner = block.inner(area);
        f.render_widget(block, area);
        let rows: [(&str, &str); 6] = [
            ("w", "запустить Мою волну"),
            ("2", "станции: жанры, настроения, занятия"),
            ("3", "мои лайки"),
            ("5", "мои плейлисты"),
            ("/", "поиск"),
            ("?", "все горячие клавиши"),
        ];
        let mut lines = vec![
            Line::from(Span::styled(
                format!("{}  ymusic", i.logo),
                Style::new().fg(palette.accent).bold(),
            )),
            Line::from(Span::styled(
                "Яндекс Музыка в терминале",
                Style::new().fg(palette.sub),
            )),
            Line::from(""),
        ];
        for (k, d) in rows {
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" {k} "),
                    Style::new().fg(palette.on_accent).bg(palette.accent).bold(),
                ),
                Span::styled(format!("  {d:<36}"), Style::new().fg(palette.sub)),
            ]));
            lines.push(Line::from(""));
        }
        let h = lines.len() as u16;
        let [v] = Layout::vertical([Constraint::Length(h)])
            .flex(Flex::Center)
            .areas(inner);
        f.render_widget(Paragraph::new(lines).alignment(Alignment::Center), v);
        return;
    }
    let title = match app.queue.source() {
        Source::None => "Очередь".into(),
        _ => app.source_name(),
    };
    let icon = if app.queue.is_wave() { i.wave } else { i.queue };
    let fetching = app.wave.as_ref().is_some_and(|w| w.fetching);
    let title = if fetching {
        format!("{title} · {}", spinner(app.tick))
    } else {
        title
    };
    let mut st = std::mem::take(&mut app.queue_state);
    render_tracks(
        f,
        area,
        app,
        app.queue.tracks(),
        &mut st,
        app.queue.pos(),
        true,
        panel(palette, icon, title),
    );
    app.queue_state = st;
}

fn draw_liked(f: &mut Frame, app: &mut App, area: Rect) {
    let palette = Palette::for_app(app);
    let title = if app.likes.loading() && app.likes.tracks().is_empty() {
        format!("Мне нравится · {}", spinner(app.tick))
    } else {
        format!("Мне нравится · {}", app.likes.tracks().len())
    };
    let playing = matches!(app.queue.source(), Source::List(n) if n.starts_with("Мне нравится"))
        .then(|| app.current().map(|c| c.id.clone()))
        .flatten()
        .and_then(|id| app.likes.tracks().iter().position(|t| t.id == id));
    let mut st = std::mem::take(&mut app.liked_state);
    render_tracks(
        f,
        area,
        app,
        app.likes.tracks(),
        &mut st,
        playing,
        false,
        panel(palette, ic(app).liked, title),
    );
    app.liked_state = st;
}

fn draw_playlists(f: &mut Frame, app: &mut App, area: Rect) {
    let palette = Palette::for_app(app);
    let i = ic(app);
    if let Some(open) = &app.playlists.open {
        let title = if open.loading && open.tracks.is_empty() {
            format!("{} · {}", open.pl.title, spinner(app.tick))
        } else {
            format!("{} · {}   Esc — к списку", open.pl.title, open.tracks.len())
        };
        let playing = (app.queue.is_list() && app.playlists.playing == Some(open.pl.key()))
            .then(|| app.current().map(|c| c.id.clone()))
            .flatten()
            .and_then(|id| open.tracks.iter().position(|t| t.id == id));
        let mut st = std::mem::take(&mut app.open_state);
        render_tracks(
            f,
            area,
            app,
            &open.tracks,
            &mut st,
            playing,
            false,
            panel(palette, i.queue, title),
        );
        app.open_state = st;
        return;
    }
    let title = if app.playlists.loading() && app.playlists.list().is_empty() {
        format!("Плейлисты · {}", spinner(app.tick))
    } else {
        format!("Плейлисты · {}", app.playlists.list().len())
    };
    let block = panel(palette, i.queue, title);
    if app.playlists.list().is_empty() && !app.playlists.loading() {
        let inner = block.inner(area);
        f.render_widget(block, area);
        let [v] = Layout::vertical([Constraint::Length(1)])
            .flex(Flex::Center)
            .areas(inner);
        f.render_widget(
            Paragraph::new(Span::styled("Плейлистов нет", Style::new().fg(palette.sub)))
                .alignment(Alignment::Center),
            v,
        );
        return;
    }
    let playing = app
        .queue
        .is_list()
        .then_some(app.playlists.playing.as_deref())
        .flatten();
    let rows: Vec<Row> = app
        .playlists
        .list()
        .iter()
        .enumerate()
        .map(|(n, p)| {
            let on = playing == Some(p.key().as_str());
            let num = if on {
                let s = if app.paused {
                    i.pause
                } else {
                    equalizer(app.tick)
                };
                Span::styled(s, Style::new().fg(palette.accent).bold())
            } else {
                Span::styled(format!("{}", n + 1), Style::new().fg(palette.muted))
            };
            let title_style = if on {
                Style::new().fg(palette.accent).bold()
            } else {
                Style::new().fg(palette.text)
            };
            Row::new(vec![
                Cell::from(Line::from(num).alignment(Alignment::Right)),
                Cell::from(Span::styled(p.title.as_str(), title_style)),
                Cell::from(
                    Line::from(Span::styled(
                        format!("{} {}", p.track_count, i.note),
                        Style::new().fg(palette.muted),
                    ))
                    .alignment(Alignment::Right),
                ),
            ])
        })
        .collect();
    let header = Row::new(vec![
        Cell::from(Line::from("#").alignment(Alignment::Right)),
        Cell::from("Название"),
        Cell::from(Line::from("Треков").alignment(Alignment::Right)),
    ])
    .style(Style::new().fg(palette.muted))
    .bottom_margin(1);
    let table = Table::new(
        rows,
        [
            Constraint::Length(4),
            Constraint::Fill(1),
            Constraint::Length(8),
        ],
    )
    .header(header)
    .column_spacing(2)
    .block(block)
    .row_highlight_style(
        Style::new()
            .bg(palette.selection)
            .add_modifier(Modifier::BOLD),
    )
    .highlight_symbol(Line::from(Span::styled(
        "▌",
        Style::new().fg(palette.accent),
    )))
    .highlight_spacing(HighlightSpacing::Always);
    f.render_stateful_widget(table, area, &mut app.playlists_state);
}

fn draw_search(f: &mut Frame, app: &mut App, area: Rect) {
    let palette = Palette::for_app(app);
    let i = ic(app);
    let [input, results] =
        Layout::vertical([Constraint::Length(3), Constraint::Min(3)]).areas(area);
    let mut spans = vec![Span::styled(
        format!("{}  ", i.search),
        Style::new().fg(palette.accent),
    )];
    if app.search.input.is_empty() && !app.search.editing {
        spans.push(Span::styled(
            "Трек или исполнитель…  (/ или i — ввод)",
            Style::new().fg(palette.muted),
        ));
    } else {
        spans.push(Span::styled(
            app.search.input.clone(),
            Style::new().fg(palette.text).bold(),
        ));
    }
    if app.search.editing && (app.tick / 2).is_multiple_of(2) {
        spans.push(Span::styled("▎", Style::new().fg(palette.accent)));
    }
    f.render_widget(
        Paragraph::new(Line::from(spans)).block(
            Block::bordered()
                .border_type(BorderType::Rounded)
                .border_style(Style::new().fg(if app.search.editing {
                    palette.accent
                } else {
                    palette.border
                }))
                .padding(Padding::horizontal(1)),
        ),
        input,
    );
    let shown = app.search.results().len();
    // Without a known total (the website API) «+» tells that more pages follow.
    let of = match app.search.total() {
        Some(total) if total > shown => format!(" из {total}"),
        Some(_) => String::new(),
        None => "+".to_string(),
    };
    let title = match (app.search.loading(), shown) {
        (true, 0) => format!("Результаты · {}", spinner(app.tick)),
        (true, _) => format!("Результаты · {shown}{of} {}", spinner(app.tick)),
        (false, _) => format!("Результаты · {shown}{of}"),
    };
    let current = app.current().map(|c| c.id.clone());
    let playing = current.and_then(|id| app.search.results().iter().position(|t| t.id == id));
    let mut st = std::mem::take(&mut app.search_state);
    render_tracks(
        f,
        results,
        app,
        app.search.results(),
        &mut st,
        playing,
        false,
        panel(palette, i.search, title),
    );
    app.search_state = st;
}

// ---------------------------------------------------------------- podcasts

fn draw_podcasts(f: &mut Frame, app: &mut App, area: Rect) {
    let palette = Palette::for_app(app);
    let [sections, mut content] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(0)]).areas(area);
    let mut tabs = Vec::new();
    for (section, title) in [
        (PodcastSection::Mine, "Мои"),
        (PodcastSection::New, "Новые выпуски"),
        (PodcastSection::Search, "Поиск"),
    ] {
        let style = if app.podcasts.section == section {
            Style::new().fg(palette.on_accent).bg(palette.accent).bold()
        } else {
            Style::new().fg(palette.sub)
        };
        tabs.push(Span::styled(format!(" {title} "), style));
    }
    f.render_widget(Paragraph::new(Line::from(tabs)), sections);
    if app.podcasts.section == PodcastSection::Search && app.podcasts.open.is_none() {
        let [input, results] =
            Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).areas(content);
        content = results;
        let podcasts = &app.podcasts;
        let mut spans = vec![Span::styled(
            format!("{}  ", ic(app).search),
            Style::new().fg(palette.accent),
        )];
        if podcasts.input.is_empty() && !podcasts.editing {
            spans.push(Span::styled(
                "Название подкаста…  (/ или i — ввод)",
                Style::new().fg(palette.muted),
            ));
        } else {
            // Keep the end and the cursor visible while editing a long query.
            let room = input.width.saturating_sub(8) as usize;
            let skip = podcasts.input.chars().count().saturating_sub(room);
            let text: String = podcasts.input.chars().skip(skip).collect();
            spans.push(Span::styled(text, Style::new().fg(palette.text).bold()));
        }
        if podcasts.editing && (app.tick / 2).is_multiple_of(2) {
            spans.push(Span::styled("▎", Style::new().fg(palette.accent)));
        }
        f.render_widget(
            Paragraph::new(Line::from(spans)).block(
                Block::bordered()
                    .border_type(BorderType::Rounded)
                    .border_style(Style::new().fg(if podcasts.editing {
                        palette.accent
                    } else {
                        palette.border
                    }))
                    .padding(Padding::horizontal(1)),
            ),
            input,
        );
    }
    if app.podcasts.open.is_some() {
        draw_podcast_episodes(f, app, content);
    } else {
        draw_podcast_shows(f, app, content);
    }
}

/// A window in a two-line podcast table, keeping the selected row in view.
fn podcast_window(
    state: &mut TableState,
    len: usize,
    height: u16,
) -> (usize, usize, Option<usize>) {
    let visible = (height.saturating_sub(2) as usize / 2).max(1);
    let selected = state.selected().filter(|&s| s < len);
    let mut offset = state.offset();
    if let Some(s) = selected {
        if s < offset {
            offset = s;
        } else if s >= offset + visible {
            offset = s + 1 - visible;
        }
    }
    offset = offset.min(len.saturating_sub(visible));
    *state.offset_mut() = offset;
    (
        offset,
        (offset + visible).min(len),
        selected.map(|s| s - offset),
    )
}

fn draw_podcast_shows(f: &mut Frame, app: &mut App, area: Rect) {
    let palette = Palette::for_app(app);
    let podcasts = &app.podcasts;
    let shown = podcasts.shows.len();
    let of = match podcasts.total {
        Some(total) if total > shown => format!(" из {total}"),
        None if podcasts.section == PodcastSection::Search && !podcasts.query.is_empty() => {
            "+".into()
        }
        _ => String::new(),
    };
    let loading = if podcasts.loading {
        format!(" · {}", spinner(app.tick))
    } else {
        String::new()
    };
    let block = panel(
        palette,
        ic(app).info,
        format!("Подкасты · {shown}{of}{loading}"),
    );
    if shown == 0 {
        let message = if podcasts.loading {
            "Загрузка подкастов…"
        } else {
            match podcasts.section {
                PodcastSection::Mine => "Пока нет подкастов — найдите их в поиске",
                PodcastSection::New => "Новых выпусков нет",
                PodcastSection::Search if podcasts.query.is_empty() => "Введите название подкаста",
                PodcastSection::Search => "Подкасты не найдены",
            }
        };
        let inner = block.inner(area);
        f.render_widget(block, area);
        f.render_widget(
            Paragraph::new(message)
                .style(Style::new().fg(palette.sub))
                .wrap(Wrap { trim: true }),
            inner,
        );
        return;
    }
    let (start, end, selected) =
        podcast_window(&mut app.podcasts.state, shown, block.inner(area).height);
    let current = app.current().filter(|t| t.is_podcast());
    let rows = app.podcasts.shows[start..end]
        .iter()
        .enumerate()
        .map(|(n, show)| {
            let on = current.is_some_and(|t| t.album_id.as_deref() == Some(show.id.as_str()));
            let style = if on {
                Style::new().fg(palette.accent).bold()
            } else {
                Style::new().fg(palette.text)
            };
            let favorite = if app.podcasts.liked.contains(&show.id) {
                " · В Моих"
            } else {
                ""
            };
            let summary = show
                .description
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("");
            let details = format!("{} вып.{}  {}", show.episodes, favorite, summary);
            Row::new(vec![
                Cell::from(Span::styled(
                    if on {
                        ic(app).play.to_string()
                    } else {
                        (start + n + 1).to_string()
                    },
                    Style::new().fg(if on { palette.accent } else { palette.muted }),
                )),
                Cell::from(vec![
                    Line::from(Span::styled(show.title.as_str(), style)),
                    Line::from(Span::styled(details, Style::new().fg(palette.sub))),
                ]),
            ])
            .height(2)
        });
    let table = Table::new(rows, [Constraint::Length(3), Constraint::Min(0)])
        .header(
            Row::new(["#", "Подкаст · выпуски / описание"])
                .style(Style::new().fg(palette.muted))
                .bottom_margin(1),
        )
        .block(block)
        .column_spacing(1)
        .row_highlight_style(Style::new().bg(palette.selection).bold())
        .highlight_symbol(Line::from(Span::styled(
            "▌",
            Style::new().fg(palette.accent),
        )))
        .highlight_spacing(HighlightSpacing::Always);
    f.render_stateful_widget(
        table,
        area,
        &mut TableState::default().with_selected(selected),
    );
}

fn podcast_progress(track: &Track) -> String {
    match &track.progress {
        Some(progress) if progress.finished => "Прослушан".into(),
        Some(progress) if progress.position > 0.0 => format!("С {}", fmt_time(progress.position)),
        _ => "Не прослушан".into(),
    }
}

fn draw_podcast_episodes(f: &mut Frame, app: &mut App, area: Rect) {
    let palette = Palette::for_app(app);
    let Some(open) = &app.podcasts.open else {
        return;
    };
    let favorite = if app.podcasts.liked.contains(&open.show.id) {
        " · В Моих"
    } else {
        ""
    };
    let loading = if open.loading {
        format!(" · {}", spinner(app.tick))
    } else {
        String::new()
    };
    let title = format!(
        "{}{} · {}/{}{}",
        open.show.title,
        favorite,
        open.tracks.len(),
        open.total,
        loading
    );
    let block = panel(palette, ic(app).info, title);
    if open.tracks.is_empty() {
        let inner = block.inner(area);
        let message = if open.loading {
            "Загрузка выпусков…"
        } else {
            "Выпусков нет"
        };
        f.render_widget(block, area);
        f.render_widget(
            Paragraph::new(message).style(Style::new().fg(palette.sub)),
            inner,
        );
        return;
    }
    let len = open.tracks.len();
    let (start, end, selected) = podcast_window(
        &mut app.podcasts.episode_state,
        len,
        block.inner(area).height,
    );
    let open = app.podcasts.open.as_ref().unwrap();
    let current = app.current().map(|t| t.id.as_str());
    let rows = open.tracks[start..end]
        .iter()
        .enumerate()
        .map(|(n, track)| {
            let on = current == Some(track.id.as_str());
            let style = if !track.available {
                Style::new().fg(palette.muted).crossed_out()
            } else if on {
                Style::new().fg(palette.accent).bold()
            } else {
                Style::new().fg(palette.text)
            };
            let marker = if on {
                if app.loading_track {
                    spinner(app.tick)
                } else if app.paused {
                    ic(app).pause
                } else {
                    ic(app).play
                }
            } else {
                ""
            };
            let number = if on {
                marker.to_string()
            } else {
                (start + n + 1).to_string()
            };
            let date = track
                .published
                .as_deref()
                .unwrap_or("Без даты")
                .split('T')
                .next()
                .unwrap_or("Без даты");
            let compact = area.width < 60;
            let progress = if on {
                let position = fmt_time(app.time_pos);
                if compact {
                    position
                } else {
                    format!("С {position}")
                }
            } else if compact {
                match &track.progress {
                    Some(progress) if progress.finished => "Готово".into(),
                    Some(progress) if progress.position > 0.0 => fmt_time(progress.position),
                    _ => "Новый".into(),
                }
            } else {
                podcast_progress(track)
            };
            let details = format!(
                "{date} · {} · {progress}",
                fmt_time(track.duration_ms as f64 / 1000.0)
            );
            let title = Span::styled(track.title.as_str(), style);
            let title = if app.is_liked(track) {
                Line::from(vec![
                    Span::styled(
                        format!("{} ", ic(app).heart),
                        Style::new().fg(palette.heart),
                    ),
                    title,
                ])
            } else {
                Line::from(title)
            };
            Row::new(vec![
                Cell::from(Span::styled(
                    number,
                    Style::new().fg(if on { palette.accent } else { palette.muted }),
                )),
                Cell::from(vec![
                    title,
                    Line::from(Span::styled(details, Style::new().fg(palette.sub))),
                ]),
            ])
            .height(2)
        });
    let table = Table::new(rows, [Constraint::Length(3), Constraint::Min(0)])
        .header(
            Row::new(["#", "Выпуск · дата / длительность / прогресс"])
                .style(Style::new().fg(palette.muted))
                .bottom_margin(1),
        )
        .block(block)
        .column_spacing(1)
        .row_highlight_style(Style::new().bg(palette.selection).bold())
        .highlight_symbol(Line::from(Span::styled(
            "▌",
            Style::new().fg(palette.accent),
        )))
        .highlight_spacing(HighlightSpacing::Always);
    f.render_stateful_widget(
        table,
        area,
        &mut TableState::default().with_selected(selected),
    );
}

/// Borrow the text while wrapping at grapheme boundaries, preferring whitespace.
/// Explicit lines make End/clamping exact without ratatui's unstable line-count API.
fn podcast_description_lines(text: &str, width: u16) -> Vec<Line<'_>> {
    if width == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for source in text.split('\n') {
        let mut rest = source.trim();
        if rest.is_empty() {
            lines.push(Line::default());
        }
        while !rest.is_empty() {
            let mut used = 0;
            let mut end = 0;
            let mut space = None;
            let span = Span::raw(rest);
            for grapheme in span.styled_graphemes(Style::default()) {
                let cells = Span::raw(grapheme.symbol).width();
                let whitespace = grapheme.symbol.chars().all(char::is_whitespace);
                if used + cells > usize::from(width) {
                    if whitespace {
                        space = Some(end);
                    }
                    break;
                }
                if whitespace {
                    space = Some(end);
                }
                used += cells;
                end += grapheme.symbol.len();
            }
            if end == rest.len() {
                lines.push(Line::raw(rest));
                break;
            }
            if end == 0 {
                // A single wide grapheme cannot fit this terminal: clip it as a unit.
                end = span
                    .styled_graphemes(Style::default())
                    .next()
                    .map_or(rest.len(), |g| g.symbol.len());
            } else if let Some(at) = space.filter(|&at| at > 0) {
                end = at;
            }
            lines.push(Line::raw(rest[..end].trim_end()));
            rest = rest[end..].trim_start();
        }
    }
    lines
}

fn draw_podcast_description(f: &mut Frame, app: &mut App) {
    let palette = Palette::for_app(app);
    if app.tab != Tab::Podcasts {
        return;
    }
    let Some((title, description)) = &app.podcasts.description else {
        return;
    };
    let [vertical] = Layout::vertical([Constraint::Percentage(85)])
        .flex(Flex::Center)
        .areas(f.area());
    let [area] = Layout::horizontal([Constraint::Max(90)])
        .flex(Flex::Center)
        .areas(vertical);
    f.render_widget(Clear, area);
    let close = keymap::hint_keys(&[A::Back, A::PodcastDescription]);
    let block = panel(palette, ic(app).info, title)
        .border_style(Style::new().fg(palette.accent))
        .title_bottom(Line::from(Span::styled(
            format!(" {close} — закрыть · ↑↓ PgUp/PgDn Home/End "),
            Style::new().fg(palette.muted),
        )));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let text = if description.trim().is_empty() {
        "Описание отсутствует"
    } else {
        description
    };
    let lines = podcast_description_lines(text, inner.width);
    let last = lines
        .len()
        .saturating_sub(inner.height as usize)
        .min(u16::MAX as usize) as u16;
    app.podcasts.description_scroll = app.podcasts.description_scroll.min(last);
    f.render_widget(
        Paragraph::new(lines).scroll((app.podcasts.description_scroll, 0)),
        inner,
    );
}

fn draw_stations(f: &mut Frame, app: &mut App, area: Rect) {
    let palette = Palette::for_app(app);
    let i = ic(app);
    let active = (app.queue.is_wave())
        .then(|| {
            app.wave
                .as_ref()
                .map(|w| (w.station.clone(), w.name.clone()))
        })
        .flatten();
    let items: Vec<ListItem> = app
        .stations
        .iter()
        .map(|row| match row {
            StationRow::Header(h) => {
                let icon = match h.as_str() {
                    "Моя волна" => i.wave,
                    "Жанры" => i.genre,
                    "Настроение" => i.mood,
                    "Занятия" => i.activity,
                    "Эпохи" => i.epoch,
                    _ => i.other,
                };
                ListItem::new(vec![
                    Line::from(""),
                    Line::from(vec![
                        Span::styled(format!("{icon}  "), Style::new().fg(palette.accent)),
                        Span::styled(h.to_uppercase(), Style::new().fg(palette.sub).bold()),
                    ]),
                ])
            }
            StationRow::Station(s) => {
                let on = active
                    .as_ref()
                    .is_some_and(|(id, name)| *id == s.id && *name == s.name);
                let line = if on {
                    let mark = if app.paused {
                        i.pause
                    } else {
                        equalizer(app.tick)
                    };
                    Line::from(vec![
                        Span::styled(format!("   {mark:<3} "), Style::new().fg(palette.accent)),
                        Span::styled(s.name.as_str(), Style::new().fg(palette.accent).bold()),
                    ])
                } else {
                    Line::from(vec![
                        Span::styled("   ·   ", Style::new().fg(palette.muted)),
                        Span::raw(s.name.as_str()),
                    ])
                };
                ListItem::new(line)
            }
        })
        .collect();
    let list = List::new(items)
        .block(panel(palette, i.stations, "Станции"))
        .highlight_style(
            Style::new()
                .bg(palette.selection)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▌")
        .highlight_spacing(HighlightSpacing::Always);
    f.render_stateful_widget(list, area, &mut app.stations_state);
}

// ---------------------------------------------------------------- player bar

fn draw_player(f: &mut Frame, app: &App, area: Rect) {
    let palette = Palette::for_app(app);
    let i = ic(app);
    let block = Block::new()
        .borders(Borders::TOP)
        .border_style(Style::new().fg(palette.border))
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let [l1, l2] = Layout::vertical([Constraint::Length(1); 2]).areas(inner);

    // volume
    let vol_icon = if app.muted || app.volume <= 0.0 {
        i.vol_off
    } else if app.volume < 35.0 {
        i.vol_lo
    } else if app.volume < 70.0 {
        i.vol_mid
    } else {
        i.vol_hi
    };
    let filled = ((app.volume.min(100.0) / 10.0).round() as usize).min(10);
    let vol_color = if app.muted {
        palette.muted
    } else {
        palette.accent
    };
    let mut right = vec![];
    let repeat = match (
        app.current().is_some_and(Track::is_podcast),
        app.queue.repeat(),
    ) {
        (false, Repeat::All) => Some(i.repeat),
        (false, Repeat::One) => Some(i.repeat_one),
        _ => None,
    };
    if let Some(icon) = repeat {
        right.push(Span::styled(
            format!("{icon}   "),
            Style::new().fg(palette.accent),
        ));
    }
    let preset = &crate::eq::PRESETS[app.eq];
    if !preset.is_flat() {
        right.push(Span::styled("EQ ", Style::new().fg(palette.accent).bold()));
        right.push(Span::styled(
            format!("{}   ", preset.name),
            Style::new().fg(palette.sub),
        ));
    }
    right.extend([
        Span::styled(format!("{vol_icon} "), Style::new().fg(vol_color)),
        Span::styled("━".repeat(filled), Style::new().fg(vol_color)),
        Span::styled("━".repeat(10 - filled), Style::new().fg(palette.border)),
        Span::styled(
            format!(" {:>3.0}%", app.volume),
            Style::new().fg(palette.sub),
        ),
    ]);
    let right = Line::from(right);

    let play_icon = if app.paused || app.current().is_none() {
        i.play
    } else {
        i.pause
    };
    let mut left = vec![
        Span::styled(format!("{} ", i.prev), Style::new().fg(palette.sub)),
        Span::styled(
            format!(" {play_icon} "),
            Style::new().fg(palette.on_accent).bg(palette.accent).bold(),
        ),
        Span::styled(format!(" {}", i.next), Style::new().fg(palette.sub)),
        Span::raw("   "),
    ];
    match app.current() {
        Some(t) => {
            if app.loading_track {
                left.push(Span::styled("Загрузка… ", Style::new().fg(palette.accent)));
            }
            left.push(Span::styled(
                t.title.as_str(),
                Style::new().fg(palette.text).bold(),
            ));
            left.push(Span::styled(
                format!("  {}", t.artists),
                Style::new().fg(palette.sub),
            ));
            if let Some(info) = app.audio_info.as_ref().filter(|_| app.show_audio_info) {
                let codec = info
                    .codec
                    .strip_suffix("-mp4")
                    .unwrap_or(&info.codec)
                    .to_uppercase();
                let text = match (info.bitrate, codec.is_empty()) {
                    (0, true) => String::new(),
                    (0, false) => format!(" ({codec})"),
                    (bitrate, true) => format!(" ({bitrate} кбит/с)"),
                    (bitrate, false) => format!(" ({bitrate} кбит/с; {codec})"),
                };
                left.push(Span::styled(text, Style::new().fg(palette.sub)));
            }
            if app.is_liked(t) {
                left.push(Span::styled(
                    format!("  {}", i.heart),
                    Style::new().fg(palette.heart),
                ));
            }
        }
        None => left.push(Span::styled(
            "Ничего не играет — нажмите w",
            Style::new().fg(palette.muted),
        )),
    }
    let [a, b] = Layout::horizontal([
        Constraint::Min(10),
        Constraint::Length(right.width() as u16),
    ])
    .spacing(2)
    .areas(l1);
    f.render_widget(Paragraph::new(Line::from(left)), a);
    f.render_widget(Paragraph::new(right).alignment(Alignment::Right), b);

    // progress
    let pos = fmt_time(app.time_pos);
    let dur = if app.remaining_time && app.duration > 0.0 {
        format!("-{}", fmt_time(app.duration - app.time_pos))
    } else {
        fmt_time(app.duration)
    };
    let bar_w = l2.width.saturating_sub((pos.len() + dur.len() + 2) as u16) as usize;
    let ratio = if app.duration > 0.0 {
        (app.time_pos / app.duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let done = ((bar_w as f64) * ratio) as usize;
    let mut spans = vec![Span::styled(
        format!("{pos} "),
        Style::new().fg(palette.sub),
    )];
    if bar_w > 0 {
        let color = if app.paused {
            palette.sub
        } else {
            palette.accent
        };
        spans.push(Span::styled("━".repeat(done), Style::new().fg(color)));
        if done < bar_w {
            spans.push(Span::styled("●", Style::new().fg(color)));
            spans.push(Span::styled(
                "━".repeat(bar_w - done - 1),
                Style::new().fg(palette.border),
            ));
        }
    }
    spans.push(Span::styled(
        format!(" {dur}"),
        Style::new().fg(palette.sub),
    ));
    f.render_widget(Paragraph::new(Line::from(spans)), l2);
}

fn draw_hints(f: &mut Frame, app: &App, area: Rect) {
    let palette = Palette::for_app(app);
    let i = ic(app);
    if let Some(s) = app.visible_status() {
        let (icon, color) = if app.status_error {
            (i.error, palette.error)
        } else {
            (i.info, palette.accent)
        };
        f.render_widget(
            Paragraph::new(Span::styled(format!(" {icon} {s}"), Style::new().fg(color))),
            area,
        );
        return;
    }
    let keys: &[(&str, &str)] =
        if app.search.editing || (app.tab == Tab::Podcasts && app.podcasts.editing) {
            &[
                ("Enter", "искать"),
                ("Esc", "отмена"),
                ("Ctrl+U", "очистить"),
            ]
        } else if let Some(modal) = &app.modal {
            match modal {
                Modal::AddTo { .. } => &[("↑↓", "выбор"), ("Enter", "добавить"), ("Esc", "отмена")],
                Modal::ConfirmRemove { .. } | Modal::ConfirmDelete { .. } => {
                    &[("Enter", "удалить"), ("Esc", "отмена")]
                }
                Modal::Rename { .. } | Modal::DownloadDir { .. } => &[
                    ("Enter", "сохранить"),
                    ("Esc", "отмена"),
                    ("Ctrl+U", "очистить"),
                ],
                Modal::NewPlaylist { .. } => &[
                    ("Enter", "создать"),
                    ("Esc", "отмена"),
                    ("Ctrl+U", "очистить"),
                ],
                Modal::OpenLink { .. } => &[
                    ("Enter", "играть"),
                    ("Esc", "отмена"),
                    ("Ctrl+U", "очистить"),
                ],
                Modal::Settings { .. } => &[
                    ("↑↓", "выбор"),
                    ("←→", "изменить"),
                    ("Enter", "открыть"),
                    ("Esc", "закрыть"),
                ],
                Modal::YnisonDevices { .. } => &[
                    ("Enter", "перенос"),
                    ("␣", "пауза"),
                    ("n/b", "трек"),
                    ("←→", "перемотка"),
                    ("+/-", "громкость"),
                    ("T/s", "повтор / случайно"),
                    ("Esc", "закрыть"),
                ],
                Modal::ConfirmLogout => &[("Enter", "выйти"), ("Esc", "отмена")],
            }
        } else {
            let actions: &[(&[Action], &str)] = if app.tab == Tab::Podcasts {
                if app.podcasts.description.is_some() {
                    &[
                        (&[A::Back, A::PodcastDescription], "закрыть"),
                        (&[A::Up, A::Down], "прокрутка"),
                        (&[A::PageUp, A::PageDown], "страницы"),
                        (&[A::Top, A::Bottom], "начало / конец"),
                    ]
                } else if app.podcasts.open.is_some() {
                    &[
                        (&[A::Activate], "продолжить"),
                        (&[A::PodcastFromStart], "с начала"),
                        (&[A::PodcastDescription], "описание"),
                        (&[A::LikeSelected], "лайк выпуска"),
                        (&[A::PodcastFavorite], "в Мои"),
                        (&[A::Back], "назад"),
                        (&[A::Help], "помощь"),
                    ]
                } else {
                    &[
                        (&[A::Activate], "выпуски"),
                        (
                            &[A::PodcastPreviousSection, A::PodcastNextSection],
                            "раздел",
                        ),
                        (&[A::Search], "поиск"),
                        (&[A::PodcastFavorite], "в Мои"),
                        (&[A::PodcastDescription], "описание"),
                        (&[A::Reload], "обновить"),
                        (&[A::Help], "помощь"),
                    ]
                }
            } else if app.tab == Tab::Playlists && app.playlists.open.is_some() {
                &[
                    (&[A::Activate], "играть"),
                    (&[A::Shuffle], "в случайном порядке"),
                    (&[A::Remove], "удалить"),
                    (&[A::AddToPlaylist], "в плейлист"),
                    (&[A::Rename], "переименовать"),
                    (&[A::Back], "назад"),
                ]
            } else {
                match app.tab {
                    Tab::Stations => &[
                        (&[A::Activate], "запустить"),
                        (&[A::PlayPause], "пауза"),
                        (&[A::Next], "далее"),
                        (&[A::LikeCurrent], "лайк"),
                        (&[A::Dislike], "дизлайк"),
                        (&[A::Help], "помощь"),
                        (&[A::Quit], "выход"),
                    ],
                    Tab::Playlists => &[
                        (&[A::Activate], "открыть"),
                        (&[A::NewPlaylist], "новый"),
                        (&[A::Shuffle], "в случайном порядке"),
                        (&[A::Rename], "переименовать"),
                        (&[A::Remove], "удалить"),
                        (&[A::Reload], "обновить"),
                        (&[A::Help], "помощь"),
                    ],
                    Tab::Liked | Tab::Search => &[
                        (&[A::Activate], "играть"),
                        (&[A::Shuffle], "в случайном порядке"),
                        (&[A::LikeSelected], "лайк"),
                        (&[A::TrackWave], "волна по треку"),
                        (&[A::PlayPause], "пауза"),
                        (&[A::Next], "далее"),
                        (&[A::Help], "помощь"),
                    ],
                    Tab::Wave => &[
                        (&[A::MyWave], "волна"),
                        (&[A::PlayPause], "пауза"),
                        (&[A::Next, A::Prev], "трек"),
                        (&[A::LikeCurrent], "лайк"),
                        (&[A::Dislike], "дизлайк"),
                        (&[A::SeekBack, A::SeekForward], "перемотка"),
                        (&[A::VolumeUp, A::VolumeDown], "громкость"),
                        (&[A::Help], "помощь"),
                        (&[A::Quit], "выход"),
                    ],
                    Tab::Podcasts => unreachable!("podcast hints are handled above"),
                }
            };
            let help = keymap::hint_keys(&[A::Help]);
            let hints: Vec<(String, &str)> = actions
                .iter()
                .map(|(a, d)| (keymap::hint_keys(a), *d))
                .collect();
            return draw_hint_line(f, app, area, &hints, &help);
        };
    let hints: Vec<(String, &str)> = keys.iter().map(|(k, d)| (k.to_string(), *d)).collect();
    draw_hint_line(f, app, area, &hints, "");
}

/// The hints, cut from the end to fit (keeping the one for `keep`, the help), and «настройки» at the
/// right edge on the main screen.
fn draw_hint_line(f: &mut Frame, app: &App, area: Rect, keys: &[(String, &str)], keep: &str) {
    let palette = Palette::for_app(app);
    // «Настройки» sit at the right edge, except while text is typed (`o` is input there).
    let about = (!app.search.editing
        && !(app.tab == Tab::Podcasts
            && (app.podcasts.editing || app.podcasts.description.is_some()))
        && app.modal.is_none())
    .then(|| {
        Line::from(vec![
            Span::styled("o", Style::new().fg(palette.accent).bold()),
            Span::styled(" настройки ", Style::new().fg(palette.muted)),
        ])
    });
    let right_w = about.as_ref().map_or(0, Line::width);
    // Drop hints from the end (keeping «? помощь») until they fit next to it.
    let hint_w = |(k, d): &&(String, &str)| Line::from(key_hint(palette, k, d).to_vec()).width();
    let mut shown: Vec<&(String, &str)> = keys.iter().collect();
    while 1 + shown.iter().map(hint_w).sum::<usize>() + right_w > area.width as usize {
        let Some(last) = shown.iter().rposition(|(k, _)| k != keep) else {
            break;
        };
        shown.remove(last);
    }
    let mut spans = vec![Span::raw(" ")];
    for (k, d) in shown {
        spans.extend(key_hint(palette, k, d));
    }
    f.render_widget(Paragraph::new(Line::from(spans)), area);
    if let Some(about) = about {
        f.render_widget(Paragraph::new(about).alignment(Alignment::Right), area);
    }
}

fn draw_help(f: &mut Frame, app: &App) {
    let palette = Palette::for_app(app);
    let i = ic(app);
    let podcasts = app.tab == Tab::Podcasts;
    let icon = |s: Section| match s {
        Section::Playback => i.play,
        Section::Ratings => i.heart,
        Section::Waves => i.wave,
        Section::Navigation => i.keys,
        Section::Playlists => i.queue,
        Section::Podcasts => i.info,
    };
    let render = |sections: &[Section]| {
        let mut lines = vec![];
        for &section in sections {
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{}  ", icon(section)),
                    Style::new().fg(palette.accent),
                ),
                Span::styled(
                    section.title().to_uppercase(),
                    Style::new().fg(palette.sub).bold(),
                ),
            ]));
            for row in keymap::ROWS.iter().filter(|r| r.section == section) {
                if podcasts
                    && row.keys.iter().any(|(_, action)| {
                        matches!(action, A::Activate | A::Shuffle | A::OpenLink | A::Dislike)
                    })
                {
                    continue;
                }
                let Some(help) = row.help else { continue };
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("   {:<12}", keymap::row_keys(row)),
                        Style::new().fg(palette.accent).bold(),
                    ),
                    Span::styled(help, Style::new().fg(palette.text)),
                ]));
            }
            lines.push(Line::from(""));
        }
        lines.pop();
        lines
    };
    let sections: &[Section] = if podcasts {
        &[
            Section::Podcasts,
            Section::Ratings,
            Section::Playback,
            Section::Navigation,
        ]
    } else {
        &Section::ALL
    };
    const COL: u16 = 46;
    let area = f.area();
    // Two columns when they fit, otherwise one (cut at the bottom on very small terminals).
    let columns = if area.width >= 2 * COL + 6 {
        let split = if podcasts { 2 } else { 3 };
        vec![render(&sections[..split]), render(&sections[split..])]
    } else {
        vec![render(sections)]
    };
    let rows = columns.iter().map(Vec::len).max().unwrap_or(0) as u16;
    let width = (columns.len() as u16 * COL + 4).min(area.width);
    let [v] = Layout::vertical([Constraint::Length((rows + 4).min(area.height))])
        .flex(Flex::Center)
        .areas(area);
    let [r] = Layout::horizontal([Constraint::Length(width)])
        .flex(Flex::Center)
        .areas(v);
    f.render_widget(Clear, r);
    let block = panel(palette, i.keys, "Горячие клавиши")
        .border_style(Style::new().fg(palette.accent))
        .title_bottom(
            Line::from(Span::styled(
                " любая клавиша — закрыть ",
                Style::new().fg(palette.muted),
            ))
            .centered(),
        )
        .padding(Padding::uniform(1));
    let inner = block.inner(r);
    f.render_widget(block, r);
    let cols = Layout::horizontal(vec![Constraint::Fill(1); columns.len()]).split(inner);
    for (lines, col) in columns.into_iter().zip(cols.iter()) {
        f.render_widget(Paragraph::new(lines), *col);
    }
}

pub const REPO_URL: &str = env!("CARGO_PKG_REPOSITORY");
pub const AUR_URL: &str = "https://aur.archlinux.org/packages/ymusic-cli";
pub const AUR_BIN_URL: &str = "https://aur.archlinux.org/packages/ymusic-cli-bin";

/// Renders `text` as a clickable link (OSC 8) in one line starting at `x`, `y`.
fn render_link(buf: &mut Buffer, x: u16, y: u16, text: &str, url: &str, style: Style) {
    let Some(width) = NonZeroU16::new(Span::raw(text).width() as u16) else {
        return;
    };
    if let Some(cell) = buf.cell_mut((x, y)) {
        cell.set_symbol(&format!("\x1b]8;;{url}\x07{text}\x1b]8;;\x07"))
            .set_style(style)
            .set_diff_option(CellDiffOption::ForcedWidth(width));
    }
}

fn draw_about(palette: Palette, f: &mut Frame, i: &Icons) {
    let link = Style::new().fg(palette.accent).underlined();
    // One entry per row: text segments (text, style, link target); an empty entry is a blank row.
    let rows: Vec<Vec<(String, Style, Option<&str>)>> = vec![
        vec![(
            format!("{}  ymusic", i.logo),
            Style::new().fg(palette.accent).bold(),
            None,
        )],
        vec![],
        vec![(
            format!("Версия {}", env!("CARGO_PKG_VERSION")),
            Style::new().fg(palette.sub),
            None,
        )],
        vec![],
        vec![],
        vec![(REPO_URL.into(), link, Some(REPO_URL))],
        vec![(AUR_URL.into(), link, Some(AUR_URL))],
        vec![(AUR_BIN_URL.into(), link, Some(AUR_BIN_URL))],
    ];
    let row_width = |row: &[(String, Style, Option<&str>)]| {
        row.iter()
            .map(|(t, ..)| Span::raw(t.as_str()).width())
            .sum::<usize>()
    };
    let widest = rows.iter().map(|r| row_width(r)).max().unwrap_or(0) as u16;
    let area = f.area();
    let [v] = Layout::vertical([Constraint::Length((rows.len() as u16 + 4).min(area.height))])
        .flex(Flex::Center)
        .areas(area);
    let [r] = Layout::horizontal([Constraint::Length((widest + 10).min(area.width))])
        .flex(Flex::Center)
        .areas(v);
    f.render_widget(Clear, r);
    let block = panel(palette, i.info, "О программе")
        .border_style(Style::new().fg(palette.accent))
        .title_bottom(
            Line::from(Span::styled(
                " любая клавиша — закрыть ",
                Style::new().fg(palette.muted),
            ))
            .centered(),
        )
        .padding(Padding::uniform(1));
    let inner = block.inner(r);
    f.render_widget(block, r);
    let buf = f.buffer_mut();
    for (n, row) in rows.iter().enumerate().take(inner.height as usize) {
        let y = inner.y + n as u16;
        let w = row_width(row) as u16;
        if w > inner.width {
            // Too narrow for links: plain, truncated text.
            let text: String = row.iter().map(|(t, ..)| t.as_str()).collect();
            buf.set_stringn(
                inner.x,
                y,
                &text,
                inner.width as usize,
                Style::new().fg(palette.sub),
            );
            continue;
        }
        let mut x = inner.x + (inner.width - w) / 2;
        for (text, style, url) in row {
            match url {
                Some(url) => render_link(buf, x, y, text, url, *style),
                None => {
                    buf.set_string(x, y, text, *style);
                }
            }
            x += Span::raw(text.as_str()).width() as u16;
        }
    }
}

fn setting_name(s: Setting) -> &'static str {
    match s {
        Setting::Quality => "Качество звука",
        Setting::Equalizer => "Эквалайзер",
        Setting::Crossfade => "Плавные переходы",
        Setting::FinishTrack => "Доигрывать трек",
        Setting::PodcastBackground => "Фоновая загрузка MP3",
        Setting::PodcastSpeed => "Скорость загрузки",
        Setting::PodcastAll => "Добавлять подкасты",
        Setting::Repeat => "Повтор",
        Setting::LessAi => "Меньше ИИ-музыки",
        Setting::Api => "API",
        Setting::Art => "Картинка",
        Setting::Icons => "Иконки Nerd Font",
        Setting::Theme => "Тема",
        Setting::Output => "Вывод звука",
        Setting::HideAccount => "Скрыть аккаунт",
        Setting::RemainingTime => "Обратный отсчёт",
        Setting::Ynison => "Ynison",
        Setting::Autoplay => "Автовоспроизведение",
        Setting::AudioInfo => "Показывать битрейт и кодек",
        Setting::DownloadDir => "Папка сохранения музыки",
        Setting::Lastfm => "Last.fm",
        Setting::YandexInterface => "Сеть Яндекс Музыки",
        Setting::LastfmInterface => "Сеть Last.fm",
        Setting::About => "О программе",
        Setting::Logout => "Выйти из аккаунта",
    }
}

/// Explanation shown under the settings list for the selected row.
fn setting_note(app: &App, s: Setting) -> String {
    match s {
        Setting::Quality => format!(
            "{} · со следующего трека",
            crate::api::QUALITIES[app.quality].note
        ),
        Setting::Equalizer => "Слышно сразу".into(),
        Setting::Crossfade => "Конец трека накладывается на начало следующего".into(),
        Setting::PodcastBackground => "Вкл. — весь MP3-выпуск, в том числе на паузе".into(),
        Setting::PodcastSpeed => "Лимит фона для MP3, плеер имеет приоритет".into(),
        Setting::PodcastAll => "В очередь — все записи списка или только выбранная".into(),
        Setting::FinishTrack => "Новый список начнётся после текущего трека".into(),
        Setting::Repeat => "T · вся очередь по кругу или один трек снова".into(),
        Setting::LessAi => "Реже ИИ-треки в рекомендациях · настройка аккаунта".into(),
        Setting::Api => "Запасной вариант — API сайта music.yandex.ru".into(),
        Setting::Art => "Над треком в «Сейчас играет»: обложка альбома или спектр".into(),
        Setting::Icons => "Без шрифта Nerd Font — простые символы".into(),
        Setting::Theme => "Цвета интерфейса меняются сразу".into(),
        Setting::Output if cfg!(target_os = "macos") => {
            "Системный вывод или PulseAudio, если он установлен".into()
        }
        Setting::Output => "Авто: PipeWire или PulseAudio, без них — прямо в ALSA".into(),
        Setting::HideAccount => "Без логина и значка Плюса в заголовке".into(),
        Setting::Ynison => "Очередь и позиция между устройствами Яндекс Музыки".into(),
        Setting::Autoplay if !app.ynison.enabled => "Доступно при включённом Ynison".into(),
        Setting::Autoplay => "При запуске продолжать трек с последнего места".into(),
        Setting::AudioInfo => "Фактический формат потока рядом с исполнителем".into(),
        Setting::DownloadDir => "Enter — изменить папку для Shift+D".into(),
        Setting::RemainingTime => "Справа от полосы — сколько осталось до конца трека".into(),
        Setting::Lastfm if !crate::api::lastfm::available() => {
            "Ключ Last.fm не задан при сборке".into()
        }
        Setting::Lastfm => match app.lastfm {
            Lastfm::Off => "Скробблинг · Enter — подключить через браузер".into(),
            Lastfm::Connecting { .. } => "Разрешите доступ в браузере · Enter — отмена".into(),
            Lastfm::On(_) => "Скробблинг включён · Enter — отключить".into(),
        },
        Setting::YandexInterface | Setting::LastfmInterface => {
            "Применится при следующем запуске".into()
        }
        Setting::About => "Версия и ссылки на проект".into(),
        Setting::Logout => "Токен будет удалён, программа закроется".into(),
    }
}

/// Centered pop-up box of the given inner size; returns the inner area.
fn popup(palette: Palette, f: &mut Frame, icon: &str, title: &str, w: u16, h: u16) -> Rect {
    popup_block(palette, f, panel(palette, icon, title.to_string()), w, h)
}

/// Like [`popup`], for a box with extra decorations (e.g. a bottom title).
fn popup_block(palette: Palette, f: &mut Frame, block: Block, w: u16, h: u16) -> Rect {
    let area = f.area();
    let [v] = Layout::vertical([Constraint::Length((h + 4).min(area.height))])
        .flex(Flex::Center)
        .areas(area);
    let [r] = Layout::horizontal([Constraint::Length((w + 4).min(area.width))])
        .flex(Flex::Center)
        .areas(v);
    f.render_widget(Clear, r);
    let block = block
        .border_style(Style::new().fg(palette.accent))
        .padding(Padding::uniform(1));
    let inner = block.inner(r);
    f.render_widget(block, r);
    inner
}

fn draw_modal(f: &mut Frame, app: &App) {
    let palette = Palette::for_app(app);
    let i = ic(app);
    let Some(modal) = &app.modal else { return };
    match modal {
        Modal::YnisonDevices { sel } => {
            let inner = popup(
                palette,
                f,
                i.note,
                "Устройства Ynison",
                54,
                (app.ynison.phones.len().min(9) + 2) as u16,
            );
            let [list, foot] =
                Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(inner);
            let label = |name: &str, id: &str| {
                let suffix = if app.ynison.active.as_deref() == Some(id) {
                    " · активен"
                } else {
                    ""
                };
                ListItem::new(format!("{name}{suffix}"))
            };
            let items: Vec<_> =
                std::iter::once(label(crate::ynison::device_title(), &app.ynison.local))
                    .chain(
                        app.ynison
                            .phones
                            .iter()
                            .map(|phone| label(&phone.title, &phone.id)),
                    )
                    .collect();
            let mut state = ratatui::widgets::ListState::default().with_selected(Some(*sel));
            f.render_stateful_widget(
                List::new(items)
                    .highlight_symbol("▌ ")
                    .highlight_style(Style::new().bg(palette.selection)),
                list,
                &mut state,
            );
            let hint = if app.ynison.phones.is_empty() {
                "Нет подключённых телефонов"
            } else {
                "Enter — перенести на выбранное устройство"
            };
            f.render_widget(
                Paragraph::new(hint).style(Style::new().fg(palette.muted)),
                foot,
            );
        }
        Modal::AddTo {
            track,
            choices,
            sel,
        } => {
            let visible = (choices.len() + 1).min(12);
            let inner = popup(
                palette,
                f,
                i.queue,
                "Добавить в плейлист",
                48,
                visible as u16 + 2,
            );
            let [head, _, list] = Layout::vertical([
                Constraint::Length(1),
                Constraint::Length(1),
                Constraint::Min(1),
            ])
            .areas(inner);
            f.render_widget(
                Paragraph::new(Span::styled(
                    format!("{} — {}", track.title, track.artists),
                    Style::new().fg(palette.sub),
                )),
                head,
            );
            let items: Vec<ListItem> = choices
                .iter()
                .map(|p| {
                    ListItem::new(Line::from(vec![
                        Span::raw(p.title.clone()),
                        Span::styled(
                            format!("  {} {}", p.track_count, i.note),
                            Style::new().fg(palette.muted),
                        ),
                    ]))
                })
                .chain([ListItem::new(Span::styled(
                    "+ Новый плейлист",
                    Style::new().fg(palette.accent),
                ))])
                .collect();
            let mut st = ratatui::widgets::ListState::default().with_selected(Some(*sel));
            let widget = List::new(items)
                .highlight_style(
                    Style::new()
                        .bg(palette.selection)
                        .add_modifier(Modifier::BOLD),
                )
                .highlight_symbol("▌ ")
                .highlight_spacing(HighlightSpacing::Always);
            f.render_stateful_widget(widget, list, &mut st);
        }
        Modal::ConfirmRemove { pl, track, .. } => {
            let inner = popup(palette, f, i.error, "Удалить трек", 48, 4);
            let lines = vec![
                Line::from(Span::styled(
                    track.title.clone(),
                    Style::new().fg(palette.text).bold(),
                )),
                Line::from(Span::styled(
                    format!("из плейлиста «{}»?", pl.title),
                    Style::new().fg(palette.sub),
                )),
                Line::from(""),
                Line::from(
                    [
                        key_hint(palette, "Enter", "удалить"),
                        key_hint(palette, "Esc", "отмена"),
                    ]
                    .concat(),
                ),
            ];
            f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
        }
        Modal::ConfirmDelete { pl } => {
            let inner = popup(palette, f, i.error, "Удалить плейлист", 48, 4);
            let lines = vec![
                Line::from(Span::styled(
                    format!("«{}» · {} {}", pl.title, pl.track_count, i.note),
                    Style::new().fg(palette.text).bold(),
                )),
                Line::from(Span::styled(
                    "Плейлист будет удалён из аккаунта.",
                    Style::new().fg(palette.sub),
                )),
                Line::from(""),
                Line::from(
                    [
                        key_hint(palette, "Enter", "удалить"),
                        key_hint(palette, "Esc", "отмена"),
                    ]
                    .concat(),
                ),
            ];
            f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
        }
        Modal::Settings { sel } => {
            let rows: Vec<_> = Setting::ALL
                .into_iter()
                .filter(|s| app.visible_setting(*s))
                .collect();
            let sel = rows
                .iter()
                .position(|s| *s == Setting::ALL[*sel])
                .unwrap_or(0);
            let n = rows.len() as u16;
            let block = panel(palette, i.settings, "Настройки").title_bottom(
                Line::from(Span::styled(
                    " Esc — закрыть окно ",
                    Style::new().fg(palette.muted),
                ))
                .centered(),
            );
            let inner = popup_block(palette, f, block, 54, n + 2);
            let [list, _, note] = Layout::vertical([
                Constraint::Min(1),
                Constraint::Length(1),
                Constraint::Length(1),
            ])
            .areas(inner);
            let items: Vec<ListItem> = rows
                .iter()
                .map(|&s| {
                    let name = setting_name(s);
                    let label = if s == Setting::Logout {
                        Style::new().fg(palette.error)
                    } else if s == Setting::Autoplay && !app.ynison.enabled {
                        Style::new().fg(palette.muted)
                    } else {
                        Style::new()
                    };
                    let mut spans = vec![Span::styled(format!("{name:<27}"), label)];
                    if let Some(v) = app.setting_value(s) {
                        if s != Setting::DownloadDir {
                            spans.push(Span::styled("‹ ", Style::new().fg(palette.muted)));
                        }
                        spans.push(Span::styled(
                            v,
                            Style::new()
                                .fg(if s == Setting::Autoplay && !app.ynison.enabled {
                                    palette.muted
                                } else {
                                    palette.accent
                                })
                                .bold(),
                        ));
                        if s != Setting::DownloadDir {
                            spans.push(Span::styled(" ›", Style::new().fg(palette.muted)));
                        }
                    }
                    ListItem::new(Line::from(spans))
                })
                .collect();
            let mut st = ratatui::widgets::ListState::default().with_selected(Some(sel));
            let widget = List::new(items)
                .highlight_style(
                    Style::new()
                        .bg(palette.selection)
                        .add_modifier(Modifier::BOLD),
                )
                .highlight_symbol("▌ ")
                .highlight_spacing(HighlightSpacing::Always);
            f.render_stateful_widget(widget, list, &mut st);
            let text = setting_note(app, rows[sel]);
            f.render_widget(
                Paragraph::new(Span::styled(text, Style::new().fg(palette.muted))),
                note,
            );
        }
        Modal::ConfirmLogout => {
            let inner = popup(palette, f, i.error, "Выход из аккаунта", 48, 4);
            let lines = vec![
                Line::from(Span::styled(
                    format!("Выйти из аккаунта {}?", app.account.login),
                    Style::new().fg(palette.text).bold(),
                )),
                Line::from(Span::styled(
                    "Токен будет удалён, программа закроется.",
                    Style::new().fg(palette.sub),
                )),
                Line::from(""),
                Line::from(
                    [
                        key_hint(palette, "Enter", "выйти"),
                        key_hint(palette, "Esc", "отмена"),
                    ]
                    .concat(),
                ),
            ];
            f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
        }
        Modal::Rename { input, .. } => {
            let inner = popup(palette, f, i.queue, "Название плейлиста", 48, 1);
            let mut spans = vec![Span::styled(
                input.clone(),
                Style::new().fg(palette.text).bold(),
            )];
            if (app.tick / 2).is_multiple_of(2) {
                spans.push(Span::styled("▎", Style::new().fg(palette.accent)));
            }
            f.render_widget(Paragraph::new(Line::from(spans)), inner);
        }
        Modal::NewPlaylist { input, track } => {
            let inner = popup(
                palette,
                f,
                i.queue,
                "Новый плейлист",
                48,
                if track.is_some() { 3 } else { 1 },
            );
            let mut spans = vec![Span::styled(
                input.clone(),
                Style::new().fg(palette.text).bold(),
            )];
            if input.is_empty() {
                spans.push(Span::styled("Название", Style::new().fg(palette.muted)));
            } else if (app.tick / 2).is_multiple_of(2) {
                spans.push(Span::styled("▎", Style::new().fg(palette.accent)));
            }
            let mut lines = vec![Line::from(spans)];
            if let Some(t) = track {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    format!("и добавить: {} — {}", t.title, t.artists),
                    Style::new().fg(palette.sub),
                )));
            }
            f.render_widget(Paragraph::new(lines), inner);
        }
        Modal::OpenLink { input } | Modal::DownloadDir { input } => {
            let (icon, title, placeholder) = if matches!(modal, Modal::DownloadDir { .. }) {
                (
                    i.settings,
                    "Папка сохранения музыки",
                    "~/Music/ymusic · по умолчанию",
                )
            } else {
                (
                    i.link,
                    "Играть по ссылке",
                    "Ссылка на трек, альбом или плейлист",
                )
            };
            let inner = popup(palette, f, icon, title, 64, 1);
            let text = Span::styled(input.as_str(), Style::new().fg(palette.text).bold());
            // Reserve a cell for the cursor and keep the end of long input visible.
            let scroll = text
                .width()
                .saturating_sub(inner.width.saturating_sub(1) as usize);
            let mut spans = vec![text];
            if input.is_empty() {
                spans.push(Span::styled(placeholder, Style::new().fg(palette.muted)));
            } else if (app.tick / 2).is_multiple_of(2) {
                spans.push(Span::styled("▎", Style::new().fg(palette.accent)));
            }
            f.render_widget(
                Paragraph::new(Line::from(spans)).scroll((0, scroll.min(u16::MAX as usize) as u16)),
                inner,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::api::Track;
    use crate::app::{App, Tab};
    use ratatui::style::Color;

    #[test]
    fn transparent_theme_background_uses_terminal_default() {
        assert_eq!(super::color("transparent", Color::Red), Color::Reset);
    }

    #[test]
    fn player_audio_info_toggle() {
        use ratatui::{Terminal, backend::TestBackend};
        let mut app = App::for_test();
        let track = Track::from_json(
            &serde_json::json!({"id": "1", "title": "Трек", "artists": [{"name": "Исполнитель"}]}),
        )
        .unwrap();
        app.queue.replace(crate::queue::Source::None, vec![track]);
        app.queue.select(0);
        app.audio_info = Some(crate::api::FileInfo {
            codec: "aac-mp4".into(),
            bitrate: 256,
            ..Default::default()
        });
        let mut term = Terminal::new(TestBackend::new(120, 3)).unwrap();
        for (enabled, codec, bitrate, expected) in [
            (false, "aac-mp4", 256, ""),
            (true, "aac-mp4", 256, " (256 кбит/с; AAC)"),
            (true, "flac-mp4", 0, " (FLAC)"),
            (true, "", 0, ""),
            (true, "he-aac-mp4", 64, " (64 кбит/с; HE-AAC)"),
        ] {
            app.show_audio_info = enabled;
            let info = app.audio_info.as_mut().unwrap();
            info.codec = codec.into();
            info.bitrate = bitrate;
            term.draw(|f| super::draw_player(f, &app, f.area()))
                .unwrap();
            let buf = term.backend().buffer();
            let text: String = (0..120).map(|x| buf[(x, 1)].symbol()).collect();
            assert!(
                text.contains(&format!("Трек  Исполнитель{expected}")),
                "{text}"
            );
            if expected.is_empty() {
                assert!(!text.contains("кбит/с") && !text.contains("AAC"));
            }
        }
    }

    #[test]
    fn spectrum_drawing() {
        use ratatui::buffer::Buffer;
        use ratatui::layout::Rect;
        // 4 bars in 8 columns: 1 column each plus a gap; 3 rows (24 eighths) high.
        let area = Rect::new(0, 0, 8, 3);
        let mut buf = Buffer::empty(area);
        super::draw_spectrum(
            super::Palette::for_theme(&crate::app::Theme::Transparent),
            &mut buf,
            area,
            &[1.0, 0.5, 0.0, 1.0 / 24.0],
        );
        let rows: Vec<String> = (0..3)
            .map(|y| (0..8).map(|x| buf[(x, y)].symbol().to_string()).collect())
            .collect();
        assert_eq!(rows, ["█       ", "█ ▄     ", "█ █   ▁ "]);
        // Narrower than the number of bars: one column each, no gaps, extra bars dropped.
        let area = Rect::new(0, 0, 2, 1);
        let mut buf = Buffer::empty(area);
        super::draw_spectrum(
            super::Palette::for_theme(&crate::app::Theme::Transparent),
            &mut buf,
            area,
            &[1.0, 1.0, 1.0],
        );
        assert_eq!((buf[(0, 0)].symbol(), buf[(1, 0)].symbol()), ("█", "█"));
    }

    #[test]
    fn palette_256() {
        use ratatui::style::Color;
        assert_eq!(super::indexed(0, 0, 0), 16);
        assert_eq!(super::indexed(255, 0, 0), 196);
        assert_eq!(super::indexed(255, 255, 255), 231);
        assert_eq!(super::indexed(128, 128, 128), 244);
        // ACCENT and SEL_BG.
        assert_eq!(super::indexed(255, 219, 77), 221);
        assert_eq!(super::indexed(42, 42, 56), 236);
        let mut buf = ratatui::buffer::Buffer::empty(ratatui::layout::Rect::new(0, 0, 2, 1));
        buf[(0, 0)]
            .set_fg(Color::Rgb(255, 0, 0))
            .set_bg(Color::Rgb(0, 0, 0));
        buf[(1, 0)].set_fg(Color::Yellow);
        super::to_256(&mut buf);
        assert_eq!(
            (buf[(0, 0)].fg, buf[(0, 0)].bg),
            (Color::Indexed(196), Color::Indexed(16))
        );
        assert_eq!(buf[(1, 0)].fg, Color::Yellow);
    }
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn theme_repaints_the_settings_window_and_the_main_screen() {
        use crate::app::{Modal, Theme};
        use ratatui::style::Color;
        let mut app = App::for_test();
        app.modal = Some(Modal::Settings { sel: 0 });
        let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
        let theme = Theme::Transparent;
        app.theme = theme.clone();
        term.draw(|f| super::draw(f, &mut app)).unwrap();
        let buffer = term.backend().buffer();
        let palette = super::Palette::for_theme(&theme);
        // An empty cell outside the dialog and the padding inside it use the same surface.
        assert_eq!(buffer[(0, 1)].bg, palette.background);
        assert_eq!(buffer[(12, 2)].bg, palette.background);
        assert_eq!(buffer[(12, 2)].fg, palette.text);
        let transparent = super::Palette::for_theme(&Theme::Transparent);
        assert_eq!(transparent.background, Color::Reset);
        assert_eq!(transparent.text, Color::Reset);
    }

    #[test]
    fn podcast_description_wrapping() {
        let lines = super::podcast_description_lines("Один два три\n\nабвгдежз\n界界界", 6);
        let text: Vec<String> = lines.iter().map(ToString::to_string).collect();
        assert_eq!(text, ["Один", "два", "три", "", "абвгде", "жз", "界界界"]);
        assert!(lines.iter().all(|line| line.width() <= 6));
        assert!(super::podcast_description_lines("текст", 0).is_empty());
        let lines = super::podcast_description_lines("👩‍💻👩‍💻", 2);
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|line| line.width() == 2));
        let lines = super::podcast_description_lines("Один два три", 8);
        assert_eq!(
            lines.iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["Один два", "три"]
        );
    }

    /// Renders every tab.
    #[test]
    fn render_smoke() {
        let mut app = App::for_test();
        let t = Track {
            id: "1".into(),
            album_id: Some("2".into()),
            title: "Выхода нет".into(),
            artists: "Сплин".into(),
            main_artist: None,
            album: "Гранатовый альбом".into(),
            duration_ms: 220_000,
            available: true,
            cover: None,
            batch: None,
            kind: crate::api::TrackKind::Music,
            progress: None,
            published: None,
        };
        app.queue.replace(
            crate::queue::Source::None,
            vec![
                Track {
                    id: "0".into(),
                    title: "Группа крови".into(),
                    artists: "Кино".into(),
                    ..t.clone()
                },
                t.clone(),
                Track {
                    id: "3".into(),
                    title: "Искала".into(),
                    artists: "Земфира".into(),
                    ..t.clone()
                },
            ],
        );
        app.queue.select(1);
        app.likes.set_loaded(vec![t.clone()]);
        app.playlists.set_loaded(
            ["Bloodborne soundtracks", "В дорогу"]
                .iter()
                .enumerate()
                .map(|(n, t)| crate::api::Playlist {
                    owner: "1".into(),
                    kind: n.to_string(),
                    title: (*t).into(),
                    track_count: 61,
                })
                .collect(),
        );
        app.playlists_state.select(Some(0));
        app.time_pos = 61.0;
        app.duration = 220.0;
        app.status.clear();
        for (w, h) in [(120, 30), (80, 24)] {
            let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
            for tab in Tab::ALL {
                app.tab = tab;
                term.draw(|f| super::draw(f, &mut app)).unwrap();
                let buf = term.backend().buffer().clone();
                let text: String = (0..buf.area.height)
                    .map(|y| {
                        (0..buf.area.width)
                            .map(|x| buf[(x, y)].symbol().to_string())
                            .collect::<String>()
                            + "\n"
                    })
                    .collect();
                println!("{text}");
                assert!(text.contains("Выхода нет"));
            }
        }
        // «Обратный отсчёт»: the time left instead of the length.
        app.remaining_time = true;
        let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
        term.draw(|f| super::draw(f, &mut app)).unwrap();
        let buf = term.backend().buffer().clone();
        let text: String = (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
                    + "\n"
            })
            .collect();
        assert!(
            text.contains("1:01 ") && text.contains(" -2:39") && !text.contains("3:40"),
            "{text}"
        );
        app.remaining_time = false;

        // Opened playlist and the pop-up dialogs.
        use crate::app::Modal;
        use crate::library::OpenPlaylist;
        let pl = app.playlists.list()[0].clone();
        app.tab = Tab::Playlists;
        app.playlists.open = Some(OpenPlaylist {
            pl: pl.clone(),
            tracks: app.queue.tracks().to_vec(),
            loading: false,
            req: 0,
        });
        app.open_state.select(Some(2));
        let modals = [
            Some(Modal::ConfirmDelete { pl: pl.clone() }),
            None,
            Some(Modal::AddTo {
                track: t.clone(),
                choices: app.playlists.list().to_vec(),
                sel: 1,
            }),
            Some(Modal::ConfirmRemove {
                pl: pl.clone(),
                index: 2,
                track: app.queue.tracks()[2].clone(),
            }),
            Some(Modal::Rename {
                pl: pl.clone(),
                input: "Новое название".into(),
            }),
            Some(Modal::Settings { sel: 2 }),
            Some(Modal::ConfirmLogout),
        ];
        let expect = [
            "Плейлист будет удалён из аккаунта.",
            "Искала",
            "Добавить в плейлист",
            "из плейлиста «Bloodborne soundtracks»?",
            "Новое название",
            "Конец трека накладывается на начало следующего",
            "Выйти из аккаунта tester?",
        ];
        for (modal, want) in modals.into_iter().zip(expect) {
            app.modal = modal;
            let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
            term.draw(|f| super::draw(f, &mut app)).unwrap();
            let buf = term.backend().buffer().clone();
            let text: String = (0..buf.area.height)
                .map(|y| {
                    (0..buf.area.width)
                        .map(|x| buf[(x, y)].symbol().to_string())
                        .collect::<String>()
                        + "\n"
                })
                .collect();
            println!("{text}");
            assert!(text.contains(want), "{want}");
        }
        app.modal = None;
        app.playlists.open = None;

        // The player bar names a non-flat equalizer preset.
        app.set_eq(crate::eq::index("rock"));
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
        term.draw(|f| super::draw(f, &mut app)).unwrap();
        let buf = term.backend().buffer().clone();
        let bar: String = (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
                    + "\n"
            })
            .filter(|l| l.contains("%"))
            .collect();
        println!("{bar}");
        assert!(bar.contains("EQ Рок"));
        app.set_eq(0);

        app.show_about = true;
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
        term.draw(|f| super::draw(f, &mut app)).unwrap();
        let buf = term.backend().buffer().clone();
        let text: String = (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
                    + "\n"
            })
            .collect();
        // What a terminal shows: replay the cells ratatui actually sends (diff against an empty
        // screen), with OSC 8 sequences stripped.
        let strip = |sym: &str| {
            let mut out = String::new();
            let mut rest = sym;
            while let Some(i) = rest.find("\x1b]8;;") {
                out.push_str(&rest[..i]);
                rest = &rest[i..];
                rest = rest.find('\x07').map_or("", |j| &rest[j + 1..]);
            }
            out + rest
        };
        let mut screen = vec![vec![' '; buf.area.width as usize]; buf.area.height as usize];
        for (x, y, cell) in ratatui::buffer::Buffer::empty(buf.area).diff(&buf) {
            for (k, ch) in strip(cell.symbol()).chars().enumerate() {
                if let Some(c) = screen[y as usize].get_mut(x as usize + k) {
                    *c = ch;
                }
            }
        }
        let plain: String = screen
            .iter()
            .map(|l| l.iter().collect::<String>() + "\n")
            .collect();
        println!("{plain}");
        for want in [
            "О программе",
            env!("CARGO_PKG_VERSION"),
            "https://github.com/iodnoorov/ymusic",
            "https://aur.archlinux.org/packages/ymusic-cli ",
            "https://aur.archlinux.org/packages/ymusic-cli-bin",
        ] {
            assert!(plain.contains(want), "{want}");
        }
        assert!(text.contains(&format!("\x1b]8;;{}\x07", super::REPO_URL)));
        assert!(text.contains(&format!("\x1b]8;;{}\x07", super::AUR_BIN_URL)));
        app.show_about = false;

        app.show_help = true;
        let mut term = Terminal::new(TestBackend::new(100, 34)).unwrap();
        term.draw(|f| super::draw(f, &mut app)).unwrap();
        let buf = term.backend().buffer().clone();
        let text: String = (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol().to_string())
                    .collect::<String>()
                    + "\n"
            })
            .collect();
        println!("{text}");
    }

    /// Kitty protocol: the cover is sent to the terminal again after switching back to
    /// an earlier track and after a resize, not only placeholders for an old image id.
    #[test]
    fn cover_retransmit() {
        use ratatui_image::picker::{Picker, ProtocolType};
        let mut app = App::for_test();
        let mut picker = Picker::halfblocks();
        picker.set_protocol_type(ProtocolType::Kitty);
        app.picker = Some(picker);
        let track = |id: &str| Track {
            id: id.into(),
            album_id: None,
            title: id.into(),
            artists: "A".into(),
            main_artist: None,
            album: String::new(),
            duration_ms: 1000,
            available: true,
            cover: Some(format!("cover-{id}")),
            batch: None,
            kind: crate::api::TrackKind::Music,
            progress: None,
            published: None,
        };
        app.queue
            .replace(crate::queue::Source::None, vec![track("a"), track("b")]);
        app.covers = ["a", "b"]
            .iter()
            .map(|id| (format!("cover-{id}"), image::DynamicImage::new_rgb8(40, 40)))
            .collect();
        let mut term = Terminal::new(TestBackend::new(120, 34)).unwrap();
        let mut transmits = |app: &mut App| {
            term.draw(|f| super::draw(f, app)).unwrap();
            term.backend()
                .buffer()
                .content()
                .iter()
                .any(|c| c.symbol().contains("_G"))
        };
        app.queue.select(0);
        assert!(transmits(&mut app), "first show");
        assert!(!transmits(&mut app), "same cover is not sent twice");
        app.queue.select(1);
        assert!(transmits(&mut app), "next track");
        app.queue.select(0);
        assert!(transmits(&mut app), "back to the previous track");
        app.on_resize();
        assert!(transmits(&mut app), "after resize");
    }

    /// Downloads a real image and renders it as sixel and half blocks. Needs network.
    #[test]
    #[ignore]
    fn cover_render() {
        use ratatui_image::picker::{Picker, ProtocolType};
        let mut app = App::for_test();
        let url = crate::api::cover_url(
            "avatars.yandex.net/get-music-misc/34161/rotor-genre-pop-icon/%%",
        );
        let img = app.api.fetch_image(&url).unwrap();
        for proto in [
            ProtocolType::Sixel,
            ProtocolType::Halfblocks,
            ProtocolType::Kitty,
        ] {
            let mut picker = Picker::halfblocks();
            picker.set_protocol_type(proto);
            app.covers = vec![(url.clone(), img.clone())];
            app.picker = Some(picker);
            app.on_resize();
            app.queue.replace(
                crate::queue::Source::None,
                vec![Track {
                    id: "1".into(),
                    album_id: None,
                    title: "Cover".into(),
                    artists: "A".into(),
                    main_artist: None,
                    album: String::new(),
                    duration_ms: 1000,
                    available: true,
                    cover: Some(url.clone()),
                    batch: None,
                    kind: crate::api::TrackKind::Music,
                    progress: None,
                    published: None,
                }],
            );
            app.queue.select(0);
            let mut term = Terminal::new(TestBackend::new(120, 34)).unwrap();
            term.draw(|f| super::draw(f, &mut app)).unwrap();
            let res = app.current_cover().unwrap().last_encoding_result();
            assert!(matches!(res, Some(Ok(()))), "{proto:?}: {res:?}");
            let buf = term.backend().buffer().clone();
            let pos = buf
                .content()
                .iter()
                .position(|c| c.symbol().len() > 8 || c.symbol() == "▀" || c.symbol() == "▄");
            let at = pos.map(|p| (p as u16 % buf.area.width, p as u16 / buf.area.width));
            println!("{proto:?}: image starts at {at:?}");
            assert!(at.is_some_and(|(x, _)| x < 34), "image not in the card");
        }
    }
}
