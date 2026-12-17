#[cfg(not(target_os = "macos"))]
compile_error!("Hokus requires macOS");

mod autostart;
mod config;
mod engine;
mod macos_app;
mod permissions;
mod tray;
mod ui;

use config::Config;
use engine::keyboard::{Keyboard, Report, Shutdown};
use iced::keyboard::key::{Code, Physical};
use iced::{Subscription, Task};
use std::time::Duration;
use std::{os::fd::AsRawFd, sync::atomic::Ordering};

#[derive(Debug, Clone)]
enum Message {
    InitTray,
    Enabled(bool),
    Modifiers(config::Modifiers),
    StartAtLogin(bool),
    EngineChanged(bool, bool),
    Report(Report),
    IconTimeout,
    CloseWindow(iced::window::Id),
    WindowOpened(iced::window::Id),
    Quit,
    PermissionPoll,
    OpenAccessibility,
    OpenInputMonitoring,
    CheckMinimized,
    Minimized(iced::window::Id, Option<bool>),
    RecordTrigger,
    RecordedTrigger(Option<String>),
    CancelRecording,
    SetTrigger(String),
    TopRowSelected(u64, Option<u64>),
    Tab(ui::views::Tab),
    IconInput(String),
    CommitIcon,
    IconMode(config::MenuBarIcon),
    ChooseIcon,
    TemplateIcon(bool),
    TrayAction(tray::Action),
}

struct App {
    config: Config,
    window: Option<iced::window::Id>,
    recording: bool,
    unsupported_key: bool,
    config_error: Option<String>,
    login_error: Option<String>,
    icon_error: Option<String>,
    header: iced::widget::image::Handle,
    tap_ready: bool,
    accessibility: bool,
    input_monitoring: bool,
    tab: ui::views::Tab,
    keyboard: std::sync::Arc<Keyboard>,
    keyboard_error: Option<String>,
    layout: engine::top_row::Layout,
    icon_draft: Option<(String, std::time::Instant)>,
    tray: Option<tray::Tray>,
}

fn open_settings(app: &mut App) -> Task<Message> {
    let (id, task) = iced::window::open(iced::window::Settings {
        size: iced::Size::new(560.0, 464.0),
        min_size: Some(iced::Size::new(520.0, 430.0)),
        position: iced::window::Position::Centered,
        exit_on_close_request: false,
        ..Default::default()
    });
    app.window = Some(id);
    task.map(Message::WindowOpened)
}

impl App {
    fn has_access(&self) -> bool {
        self.tap_ready && self.accessibility && self.input_monitoring
    }

    fn sync_keyboard(&mut self, detect: bool) {
        let mut effective = self.config.clone();
        effective.enabled &= self.has_access();
        if let Err(error) = self.keyboard.submit(effective, self.recording, detect) {
            self.keyboard_error = Some(error);
        }
    }
}

fn update(app: &mut App, message: Message) -> Task<Message> {
    let was_recording = app.recording;
    let mut next = app.config.clone();
    let icon_change = matches!(
        message,
        Message::CommitIcon | Message::IconMode(_) | Message::ChooseIcon | Message::TemplateIcon(_)
    );
    match message {
        Message::InitTray => {
            match tray::Tray::new(next.enabled, &next.menu_bar_icon, next.template_icon) {
                Ok((tray, warning)) => {
                    app.tray = Some(tray);
                    app.icon_error = warning;
                }
                Err(error) => {
                    show_error(&format!("Could not create menu: {error}"));
                    return Task::done(Message::Quit);
                }
            }
            return Task::none();
        }
        Message::Enabled(value) => next.enabled = value,
        Message::Modifiers(value) => next.modifiers = value,
        Message::RecordTrigger => {
            app.unsupported_key = false;
            app.recording = !app.recording;
            app.sync_keyboard(false);
            return Task::none();
        }
        Message::RecordedTrigger(Some(trigger)) if app.recording => {
            next.trigger = trigger;
            app.recording = false;
        }
        Message::RecordedTrigger(None) if app.recording => {
            app.unsupported_key = true;
            return Task::none();
        }
        Message::CancelRecording => {
            if app.recording {
                app.recording = false;
                app.sync_keyboard(false);
            }
            return Task::none();
        }
        Message::RecordedTrigger(_) => return Task::none(),
        Message::SetTrigger(trigger) => {
            app.recording = false;
            next.trigger = trigger;
        }
        Message::Tab(tab) => {
            app.tab = tab;
            if app.recording || tab == ui::views::Tab::TopRow {
                app.recording = false;
                app.sync_keyboard(tab == ui::views::Tab::TopRow);
            }
            return Task::none();
        }
        Message::TopRowSelected(source, target) => {
            next.set_top_row_key(source, target);
        }
        Message::IconInput(value) => {
            app.icon_draft = Some((value, std::time::Instant::now()));
            return Task::perform(
                async { tokio::time::sleep(Duration::from_millis(350)).await },
                |_| Message::IconTimeout,
            );
        }
        Message::CommitIcon => {
            let Some((value, _)) = app.icon_draft.take() else {
                return Task::none();
            };
            match &mut next.menu_bar_icon {
                config::MenuBarIcon::Emoji(current)
                | config::MenuBarIcon::SfSymbol(current)
                | config::MenuBarIcon::CustomImage(current) => *current = value,
                config::MenuBarIcon::Default => {}
            }
        }
        Message::IconMode(mode) => {
            if matches!(mode, config::MenuBarIcon::Default) {
                next.template_icon = true;
            }
            app.icon_draft = None;
            next.menu_bar_icon = mode;
        }
        Message::ChooseIcon => {
            if let Some(path) = rfd::FileDialog::new()
                .add_filter("Menu bar image", &["png", "ico"])
                .pick_file()
            {
                app.icon_draft = None;
                next.menu_bar_icon =
                    config::MenuBarIcon::CustomImage(path.to_string_lossy().into_owned());
                next.template_icon = path
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("png"));
            } else {
                return Task::none();
            }
        }
        Message::TemplateIcon(value) => next.template_icon = value,
        Message::Report(report) => {
            app.keyboard_error = report.error;
            if let Some(layout) = report.layout {
                app.layout = layout;
            }
            return Task::none();
        }
        Message::EngineChanged(ready, detect) => {
            app.tap_ready = ready;
            app.sync_keyboard(detect);
            return Task::none();
        }
        Message::IconTimeout => {
            if app
                .icon_draft
                .as_ref()
                .is_some_and(|(_, at)| at.elapsed() >= Duration::from_millis(350))
            {
                return update(app, Message::CommitIcon);
            }
            return Task::none();
        }
        Message::CloseWindow(id) => {
            if app.recording {
                app.recording = false;
                app.sync_keyboard(false);
            }
            app.window = None;
            macos_app::set_accessory(true);
            return iced::window::close(id);
        }
        Message::WindowOpened(id) => {
            app.window = Some(id);
            macos_app::configure_titlebar();
            return Task::none();
        }
        Message::Quit => {
            if app.icon_draft.is_some() {
                let _ = update(app, Message::CommitIcon);
            }
            if let Err(error) = app.keyboard.stop() {
                show_error(&format!("Could not restore keyboard settings: {error}"));
            }
            return iced::exit();
        }
        Message::PermissionPoll => {
            let permissions = permissions::check();
            if permissions != (app.accessibility, app.input_monitoring) {
                (app.accessibility, app.input_monitoring) = permissions;
                app.sync_keyboard(false);
            }
            if app.window.is_some() {
                let enabled = autostart::enabled();
                if enabled != app.config.start_at_login {
                    app.config.start_at_login = enabled;
                    app.login_error = None;
                }
            }
            return Task::none();
        }
        Message::OpenAccessibility => {
            permissions::open_accessibility();
            return Task::none();
        }
        Message::OpenInputMonitoring => {
            permissions::open_input_monitoring();
            return Task::none();
        }
        Message::CheckMinimized => {
            if let Some(id) = app.window {
                return iced::window::get_minimized(id)
                    .map(move |minimized| Message::Minimized(id, minimized));
            }
            return Task::none();
        }
        Message::Minimized(id, Some(true)) if app.window == Some(id) => {
            return Task::done(Message::CloseWindow(id));
        }
        Message::Minimized(_, _) => return Task::none(),
        Message::StartAtLogin(value) => {
            app.login_error = autostart::set(value).err();
            app.config.start_at_login = autostart::enabled();
            return Task::none();
        }
        Message::TrayAction(action) => match action {
            tray::Action::ToggleEnabled => next.enabled = !next.enabled,
            tray::Action::OpenSettings => {
                macos_app::set_accessory(false);
                if app.window.is_none() {
                    return open_settings(app);
                }
                let id = app.window.unwrap();
                return Task::batch([
                    iced::window::minimize(id, false),
                    iced::window::gain_focus(id),
                ]);
            }
            tray::Action::Quit => return Task::done(Message::Quit),
        },
    }
    match config::save(&next) {
        Ok(()) => {
            app.config = next;
            app.config_error = None;
        }
        Err(error) => {
            let message = format!("Settings could not be saved: {error}");
            eprintln!("Hokus {message}");
            app.config_error = Some(message);
            if let Some(tray) = &app.tray {
                tray.sync(app.config.enabled);
            }
            if was_recording && !app.recording {
                app.sync_keyboard(false);
            }
            return Task::none();
        }
    }
    if icon_change {
        if let Some(tray) = &app.tray {
            app.icon_error = tray
                .set_icon(&app.config.menu_bar_icon, app.config.template_icon)
                .err();
        }
    } else {
        if let Some(tray) = &app.tray {
            tray.sync(app.config.enabled);
        }
        app.sync_keyboard(false);
    }
    Task::none()
}

fn subscription(app: &App) -> Subscription<Message> {
    let seconds = if app.window.is_none() && app.has_access() {
        10
    } else {
        2
    };
    let permissions =
        iced::time::every(Duration::from_secs(seconds)).map(|_| Message::PermissionPoll);
    if app.window.is_none() {
        return permissions;
    }
    let close = iced::window::close_requests().map(Message::CloseWindow);
    if !app.recording {
        return Subscription::batch([permissions, close]);
    }
    let keyboard = iced::event::listen_with(|event, _status, _id| {
        if matches!(event, iced::Event::Window(iced::window::Event::Unfocused)) {
            return Some(Message::CancelRecording);
        }
        if let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { physical_key, .. }) = event
        {
            return Some(Message::RecordedTrigger(physical_keycode(physical_key)));
        }
        None
    });
    Subscription::batch([permissions, close, keyboard])
}

fn physical_keycode(key: Physical) -> Option<String> {
    if let Physical::Code(code) = key {
        let keycode = match code {
            Code::CapsLock => return Some("CapsLock".into()),
            Code::SuperRight => return Some("RightCommand".into()),
            Code::Fn => return Some("Fn".into()),
            Code::KeyA => 0x00,
            Code::KeyS => 0x01,
            Code::KeyD => 0x02,
            Code::KeyF => 0x03,
            Code::KeyH => 0x04,
            Code::KeyG => 0x05,
            Code::KeyZ => 0x06,
            Code::KeyX => 0x07,
            Code::KeyC => 0x08,
            Code::KeyV => 0x09,
            Code::KeyB => 0x0b,
            Code::KeyQ => 0x0c,
            Code::KeyW => 0x0d,
            Code::KeyE => 0x0e,
            Code::KeyR => 0x0f,
            Code::KeyY => 0x10,
            Code::KeyT => 0x11,
            Code::Digit1 => 0x12,
            Code::Digit2 => 0x13,
            Code::Digit3 => 0x14,
            Code::Digit4 => 0x15,
            Code::Digit6 => 0x16,
            Code::Digit5 => 0x17,
            Code::Equal => 0x18,
            Code::Digit9 => 0x19,
            Code::Digit7 => 0x1a,
            Code::Minus => 0x1b,
            Code::Digit8 => 0x1c,
            Code::Digit0 => 0x1d,
            Code::BracketRight => 0x1e,
            Code::KeyO => 0x1f,
            Code::KeyU => 0x20,
            Code::BracketLeft => 0x21,
            Code::KeyI => 0x22,
            Code::KeyP => 0x23,
            Code::Enter => 0x24,
            Code::KeyL => 0x25,
            Code::KeyJ => 0x26,
            Code::Quote => 0x27,
            Code::KeyK => 0x28,
            Code::Semicolon => 0x29,
            Code::Backslash => 0x2a,
            Code::Comma => 0x2b,
            Code::Slash => 0x2c,
            Code::KeyN => 0x2d,
            Code::KeyM => 0x2e,
            Code::Period => 0x2f,
            Code::Tab => 0x30,
            Code::Space => 0x31,
            Code::Backquote => 0x32,
            Code::Backspace => 0x33,
            Code::Escape => 0x35,
            Code::SuperLeft => 0x37,
            Code::ShiftLeft => 0x38,
            Code::AltLeft => 0x3a,
            Code::ControlLeft => 0x3b,
            Code::ShiftRight => 0x3c,
            Code::AltRight => 0x3d,
            Code::ControlRight => 0x3e,
            Code::ArrowLeft => 0x7b,
            Code::ArrowRight => 0x7c,
            Code::ArrowDown => 0x7d,
            Code::ArrowUp => 0x7e,
            _ => return None,
        };
        Some(format!("Keycode-{keycode}"))
    } else {
        None
    }
}

fn acquire_instance_lock() -> Result<std::fs::File, String> {
    use std::fs::{self, OpenOptions};

    let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
    let directory = std::path::PathBuf::from(home).join("Library/Caches/Hokus");
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(directory.join("instance.lock"))
        .map_err(|error| error.to_string())?;
    let result = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if result != 0 {
        return Err("another Hokus process is already running".into());
    }
    Ok(file)
}

fn show_error(message: &str) {
    eprintln!("Hokus: {message}");
    rfd::MessageDialog::new()
        .set_title("Hokus")
        .set_description(message)
        .set_level(rfd::MessageLevel::Error)
        .show();
}

// Iced only schedules timers and UI messages; keyboard work has dedicated threads.
struct UiExecutor(tokio::runtime::Runtime);

impl iced::Executor for UiExecutor {
    fn new() -> std::io::Result<Self> {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_time()
            .build()
            .map(Self)
    }

    fn spawn(&self, future: impl std::future::Future<Output = ()> + Send + 'static) {
        self.0.spawn(future);
    }

    fn enter<R>(&self, f: impl FnOnce() -> R) -> R {
        let _guard = self.0.enter();
        f()
    }
}

async fn monitor_keyboard(
    engine: std::sync::Arc<engine::event_tap::EngineState>,
    reports: std::sync::mpsc::Receiver<Report>,
    send: iced::futures::channel::mpsc::UnboundedSender<Message>,
) {
    let mut ready = false;
    while !engine::watchdog::TERMINATING.load(Ordering::Relaxed) {
        while let Ok(report) = reports.try_recv() {
            let _ = send.unbounded_send(Message::Report(report));
        }
        let detect = engine::watchdog::take_pending();
        let active = engine.ready.load(Ordering::Relaxed);
        if detect || active != ready {
            ready = active;
            let _ = send.unbounded_send(Message::EngineChanged(ready, detect));
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

fn main() -> iced::Result {
    let _instance_lock = match acquire_instance_lock() {
        Ok(lock) => lock,
        Err(error) => {
            eprintln!("Hokus did not start: {error}");
            return Ok(());
        }
    };
    if let Err(error) = engine::hidutil::recover_pending() {
        show_error(&format!("Keyboard recovery failed: {error}"));
        return Ok(());
    }
    let mut config = match config::load() {
        Ok(config) => config,
        Err(error) => {
            show_error(&error);
            return Ok(());
        }
    };
    let login_error = autostart::migrate().err();
    config.start_at_login = autostart::enabled();
    let background = std::env::args().any(|arg| arg == "--background");
    let (send, actions) = iced::futures::channel::mpsc::unbounded();
    if !background {
        let launch = send.clone();
        autostart::observe_launch(move || {
            let _ = launch.unbounded_send(Message::TrayAction(tray::Action::OpenSettings));
        });
    }
    let minimized = send.clone();
    macos_app::observe_minimize(move || {
        let _ = minimized.unbounded_send(Message::CheckMinimized);
    });
    let menu = send.clone();
    tray::Tray::listen(move |action| {
        let _ = menu.unbounded_send(Message::TrayAction(action));
    });
    macos_app::set_accessory(true);
    let (accessibility, input_monitoring) = permissions::check();
    let engine = engine::event_tap::EngineState::new();
    if let Err(error) = engine::event_tap::start(engine.clone()) {
        show_error(&format!("Event tap failed: {error}"));
        return Ok(());
    }
    if let Err(error) = engine::watchdog::start() {
        eprintln!("Hokus could not start its HID watchdog: {error}");
    }
    engine::watchdog::register_wake();
    let (keyboard, reports) = match Keyboard::start(engine.clone()) {
        Ok(worker) => worker,
        Err(error) => {
            show_error(&format!("Keyboard worker failed: {error}"));
            return Ok(());
        }
    };
    let _shutdown = Shutdown(keyboard.clone());
    engine::watchdog::register_shutdown(keyboard.clone());
    let initial = App {
        config: config.clone(),
        window: None,
        recording: false,
        unsupported_key: false,
        config_error: None,
        login_error,
        icon_error: None,
        tap_ready: false,
        header: {
            let icon =
                image::load_from_memory(include_bytes!(concat!(env!("OUT_DIR"), "/header.png")))
                    .expect("invalid bundled header icon")
                    .into_rgba8();
            iced::widget::image::Handle::from_rgba(icon.width(), icon.height(), icon.into_raw())
        },
        accessibility,
        input_monitoring,
        tab: ui::views::Tab::Hyper,
        keyboard,
        layout: Default::default(),
        keyboard_error: None,
        icon_draft: None,
        tray: None,
    };
    iced::daemon("Hokus", update, ui::views::view)
        .executor::<UiExecutor>()
        .theme(|_, _| ui::theme::theme())
        .subscription(subscription)
        .run_with(move || {
            (
                initial,
                Task::batch([
                    // Winit tries to focus every visible window during AppKit launch.
                    Task::done(Message::InitTray),
                    Task::stream(actions),
                    Task::perform(monitor_keyboard(engine, reports, send), |_| Message::Quit),
                ]),
            )
        })
}
