use super::theme::{self, muted, STRONG};
use crate::{
    config::{MenuBarIcon, Modifiers, TOP_ROW},
    App, Message,
};
use iced::{
    widget::{
        button, column, container, horizontal_rule, horizontal_space, image, pick_list, row,
        scrollable, text, text_input, toggler, Column, Row,
    },
    Alignment::Center,
    Color, Element,
    Length::Fill,
};
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tab {
    Hyper,
    TopRow,
    General,
}

pub fn view(app: &App, _: iced::window::Id) -> Element<'_, Message> {
    let (status, color) = if app.keyboard_error.is_some() {
        ("Mapping failed", Color::from_rgb8(255, 158, 130))
    } else if !app.config.enabled {
        ("Paused", muted())
    } else if app.recording {
        ("Recording", muted())
    } else if !app.has_access() {
        ("Permissions needed", Color::from_rgb8(255, 193, 104))
    } else {
        ("Active", Color::from_rgb8(98, 220, 154))
    };
    let header = row![
        image(app.header.clone()).width(34).height(34),
        text("Hokus").size(20).font(STRONG),
        horizontal_space(),
        text(status).size(13).color(color),
        toggler(app.config.enabled)
            .style(theme::switch)
            .size(22)
            .on_toggle(Message::Enabled)
    ]
    .align_y(Center)
    .spacing(10);
    let tabs = row([
        ("Hyper key", Tab::Hyper),
        ("Top row", Tab::TopRow),
        ("General", Tab::General),
    ]
    .into_iter()
    .map(|(name, tab)| segment(name, app.tab == tab, Message::Tab(tab))));
    let body = match app.tab {
        Tab::Hyper => hyper(app),
        Tab::TopRow => top_row(app),
        Tab::General => general(app),
    };
    let mut content = Column::new().spacing(12);
    if app.recording && app.unsupported_key {
        content = content
            .push(text("Unsupported trigger. Choose another key or cancel recording.").size(13));
    }
    for warning in [
        &app.keyboard_error,
        &app.config_error,
        &app.icon_error,
        &app.login_error,
    ]
    .into_iter()
    .flatten()
    {
        content = content.push(
            text(warning)
                .size(13)
                .color(Color::from_rgb8(255, 171, 144)),
        );
    }
    container(
        column![
            header,
            container(tabs).padding(3).style(theme::card),
            scrollable(content.push(body).width(Fill)).height(Fill)
        ]
        .spacing(16),
    )
    .padding(iced::Padding {
        top: 32.,
        right: 24.,
        bottom: 20.,
        left: 24.,
    })
    .into()
}

fn segment(name: &'static str, selected: bool, message: Message) -> Element<'static, Message> {
    button(text(name).size(13).font(STRONG).center().width(Fill))
        .padding([7, 2])
        .width(Fill)
        .style(theme::segment(selected))
        .on_press_maybe((!selected).then_some(message))
        .into()
}

fn group<'a>(rows: Column<'a, Message>) -> Element<'a, Message> {
    container(rows.spacing(10).width(Fill))
        .padding([13, 16])
        .style(theme::card)
        .into()
}

fn label(title: &str) -> iced::widget::Text<'_> {
    text(title).size(14).font(STRONG)
}

fn key(
    symbol: &'static str,
    name: &'static str,
    selected: bool,
    next: Modifiers,
) -> Element<'static, Message> {
    button(
        column![
            text(symbol).size(19).shaping(text::Shaping::Advanced),
            text(name).size(12).font(STRONG),
        ]
        .width(Fill)
        .align_x(Center)
        .spacing(3),
    )
    .width(Fill)
    .padding([8, 2])
    .style(theme::key(selected))
    .on_press(Message::Modifiers(next))
    .into()
}

fn hyper(app: &App) -> Element<'_, Message> {
    let trigger = match app.config.trigger.as_str() {
        "CapsLock" => "Caps Lock",
        "RightCommand" => "Right Command",
        "Fn" => "Fn / Globe",
        value => value,
    };
    let m = app.config.modifiers;
    let chord = row![
        key(
            "⌃",
            "Control",
            m.include_control,
            Modifiers {
                include_control: !m.include_control,
                ..m
            }
        ),
        key(
            "⌥",
            "Option",
            m.include_option,
            Modifiers {
                include_option: !m.include_option,
                ..m
            }
        ),
        key(
            "⌘",
            "Command",
            m.include_command,
            Modifiers {
                include_command: !m.include_command,
                ..m
            }
        ),
        key(
            "⇧",
            "Shift",
            m.include_shift,
            Modifiers {
                include_shift: !m.include_shift,
                ..m
            }
        ),
        key(
            "fn",
            "Function",
            m.include_fn,
            Modifiers {
                include_fn: !m.include_fn,
                ..m
            }
        ),
    ]
    .spacing(8);
    let presets = [
        ("Caps Lock", "CapsLock"),
        ("Right Command", "RightCommand"),
        ("Fn / Globe", "Fn"),
    ];
    let selected = presets
        .iter()
        .find(|(_, id)| *id == app.config.trigger)
        .map(|(name, _)| *name);
    let trigger_menu = pick_list(presets.map(|p| p.0), selected, move |name| {
        let id = presets.iter().find(|p| p.0 == name).unwrap().1;
        Message::SetTrigger(id.into())
    })
    .placeholder(trigger)
    .text_size(13)
    .style(theme::menu)
    .padding([6, 10])
    .width(156);
    let preview = if app.recording {
        "Press a key to record it".into()
    } else if m.flags().is_empty() {
        format!("Select a modifier to activate {trigger}")
    } else {
        format!("Hold {trigger} to press these modifiers together.")
    };
    column![
        group(column![row![
            text("Trigger key").size(14),
            horizontal_space(),
            trigger_menu,
            button(text(if app.recording { "Cancel" } else { "Record…" }).size(13))
                .style(theme::action)
                .padding([6, 10])
                .on_press(Message::RecordTrigger)
        ]
        .align_y(Center)
        .spacing(8)]),
        column![chord, text(preview).size(13).color(muted())]
            .spacing(9)
            .align_x(Center),
        column![
            label("Permissions"),
            group(column![
                permission(
                    "Accessibility",
                    app.accessibility,
                    Message::OpenAccessibility
                ),
                horizontal_rule(1).style(theme::divider),
                permission(
                    "Input Monitoring",
                    app.input_monitoring,
                    Message::OpenInputMonitoring
                )
            ])
        ]
        .spacing(8)
    ]
    .spacing(18)
    .into()
}

fn permission(name: &'static str, ready: bool, action: Message) -> Row<'static, Message> {
    row![
        text(name).size(14),
        horizontal_space(),
        button(
            text(if ready {
                "Allowed"
            } else {
                "Open System Settings…"
            })
            .size(13)
            .color(if ready {
                muted()
            } else {
                Color::from_rgb8(105, 180, 255)
            })
        )
        .padding(1)
        .style(button::text)
        .on_press(action)
    ]
    .align_y(Center)
}

fn general(app: &App) -> Element<'_, Message> {
    let mode = &app.config.menu_bar_icon;
    let modes = [
        ("Default", MenuBarIcon::Default),
        ("Text", MenuBarIcon::Emoji(String::new())),
        ("SF Symbol", MenuBarIcon::SfSymbol(String::new())),
        ("Image", MenuBarIcon::CustomImage(String::new())),
    ];
    let segments = row(modes.into_iter().map(|(name, option)| {
        segment(
            name,
            std::mem::discriminant(mode) == std::mem::discriminant(&option),
            Message::IconMode(option),
        )
    }));
    let mut icon = column![segments];
    if let Some(value) = mode.value() {
        let value = app.icon_draft.as_ref().map_or(value, |(draft, _)| draft);
        let hint = match mode {
            MenuBarIcon::Emoji(_) => "Emoji or text",
            MenuBarIcon::SfSymbol(_) => "Symbol name, e.g. keyboard",
            _ => "Choose a PNG or ICO image",
        };
        let mut input = row![text_input(hint, value)
            .size(14)
            .padding(8)
            .on_input(Message::IconInput)
            .on_submit(Message::CommitIcon)]
        .spacing(8);
        if matches!(mode, MenuBarIcon::CustomImage(_)) {
            input = input.push(
                button(text("Choose…").size(14))
                    .style(theme::action)
                    .on_press(Message::ChooseIcon),
            );
        }
        icon = icon.push(input);
    }
    if !matches!(mode, MenuBarIcon::Emoji(_)) {
        icon = icon.push(horizontal_rule(1).style(theme::divider)).push(
            row![
                text("Adaptive monochrome").size(14),
                horizontal_space(),
                toggler(app.config.template_icon)
                    .style(theme::switch)
                    .size(19)
                    .on_toggle(Message::TemplateIcon)
            ]
            .align_y(Center),
        );
    }
    column![
        column![label("Menu bar icon"), group(icon)].spacing(8),
        group(column![row![
            text("Open at Login").size(14),
            horizontal_space(),
            toggler(app.config.start_at_login)
                .style(theme::switch)
                .size(19)
                .on_toggle(Message::StartAtLogin)
        ]
        .align_y(Center)]),
        row![
            horizontal_space(),
            button(text("Quit Hokus").size(13))
                .style(theme::action)
                .on_press(Message::Quit)
        ]
    ]
    .spacing(18)
    .into()
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Target(&'static str, Option<u64>);

impl std::fmt::Display for Target {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

static TARGETS: LazyLock<Vec<Target>> = LazyLock::new(|| {
    let mut keys = vec![Target("Default", None)];
    keys.extend(TOP_ROW.map(|(name, usage)| Target(name, Some(usage))));
    for (name, code) in [
        ("Escape", 41),
        ("Return", 40),
        ("Tab", 43),
        ("Space", 44),
        ("Delete", 42),
        ("Forward delete", 76),
        ("Left arrow", 80),
        ("Right arrow", 79),
        ("Up arrow", 82),
        ("Down arrow", 81),
        ("Home", 74),
        ("End", 77),
        ("Page up", 75),
        ("Page down", 78),
        ("Control", 224),
        ("Shift", 225),
        ("Option", 226),
        ("Command", 227),
        ("Right Control", 228),
        ("Right Shift", 229),
        ("Right Option", 230),
        ("Right Command", 231),
    ] {
        keys.push(Target(name, Some(0x700000000 | code)));
    }
    for (first, names) in [
        (
            58,
            &[
                "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
            ][..],
        ),
        (
            104,
            &["F13", "F14", "F15", "F16", "F17", "F18", "F19", "F20"],
        ),
        (
            4,
            &[
                "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P",
                "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z",
            ],
        ),
        (30, &["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"]),
        (
            45,
            &["-", "=", "[", "]", "\\", "#", ";", "'", "`", ",", ".", "/"],
        ),
    ] {
        keys.extend(
            names
                .iter()
                .enumerate()
                .map(|(i, name)| Target(name, Some(0x700000000 + first + i as u64))),
        );
    }
    keys
});

static HYPER_TARGETS: LazyLock<Vec<Target>> = LazyLock::new(|| {
    let mut targets = TARGETS.clone();
    if let Some(target) = targets.iter_mut().find(|t| t.1 == Some(crate::config::F18)) {
        target.0 = "Hyper (F18)";
    }
    targets
});

fn top_row(app: &App) -> Element<'_, Message> {
    let targets = if app.config.trigger == "CapsLock"
        && app.config.suppress_native_behavior
        && !app.config.modifiers.flags().is_empty()
    {
        HYPER_TARGETS.as_slice()
    } else {
        TARGETS.as_slice()
    };
    let mut controls = app.layout.controls.clone();
    for saved in &app.config.top_row_mappings {
        if !controls.iter().any(|&(_, key)| key == saved.from) {
            if let Some(name) = crate::config::control_name(saved.from) {
                controls.push((name, saved.from));
            }
        }
    }
    let mapping = |index: usize| {
        let (name, source) = controls[index];
        let target = app
            .config
            .top_row_mappings
            .iter()
            .find(|m| m.from == source)
            .map(|m| m.to);
        let selected = targets.iter().find(|t| t.1 == target).copied();
        row![
            text(name).size(12).width(101),
            pick_list(targets, selected, move |key| {
                Message::TopRowSelected(source, key.1)
            })
            .placeholder("Custom mapping")
            .text_size(12)
            .style(theme::menu)
            .padding([7, 5])
            .width(Fill)
        ]
        .align_y(Center)
        .width(Fill)
    };
    let half = controls.len().div_ceil(2);
    let rows = column((0..half).map(|i| {
        let pair = row![mapping(i)].spacing(16);
        if i + half < controls.len() {
            pair.push(mapping(i + half)).into()
        } else {
            pair.push(horizontal_space()).into()
        }
    }));
    let mut info = if app.layout.standard_keys {
        "Standard function keys are on. Hold Fn to use printed controls.".to_owned()
    } else {
        "Default restores the printed action.".to_owned()
    };
    if app.layout.fallback {
        info.push_str(" No layout reported. Showing common Apple controls.");
    }
    if app.layout.unsupported {
        info.push_str(" Unrecognized keys are unavailable.");
    }
    if !app.config.f_key_mappings.is_empty() {
        info.push_str(" Existing F-key shortcuts are separate.");
    }
    let mut body = column![
        label("Brightness, media and system controls"),
        text(info).size(13).color(muted())
    ]
    .spacing(10);
    if half > 0 {
        body = body.push(group(rows));
    }
    body.into()
}
