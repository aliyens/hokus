use iced::{
    font,
    widget::{button, container, pick_list, rule, toggler},
    Background, Border, Color, Font, Theme,
};

pub const STRONG: Font = Font {
    weight: font::Weight::Semibold,
    ..Font::DEFAULT
};

pub fn blue() -> Color {
    Color::from_rgb8(0x0a, 0x84, 0xff)
}

pub fn text_color() -> Color {
    Color::from_rgb8(0xf5, 0xf5, 0xf7)
}

pub fn muted() -> Color {
    Color::from_rgb8(0xaf, 0xb5, 0xc0)
}

pub fn menu(theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let mut style = pick_list::default(theme, status);
    style.background = Color::from_rgb8(48, 52, 61).into();
    style.border.radius = 6.0.into();
    if matches!(status, pick_list::Status::Active) {
        style.border.color = Color::from_rgb8(66, 70, 80);
    }
    style.handle_color = muted();
    style
}

pub fn switch(theme: &Theme, status: toggler::Status) -> toggler::Style {
    let mut style = toggler::default(theme, status);
    style.foreground = Color::WHITE;
    if matches!(
        status,
        toggler::Status::Active { is_toggled: false }
            | toggler::Status::Hovered { is_toggled: false }
    ) {
        style.background = Color::from_rgb8(80, 84, 94);
    }
    style
}

pub fn divider(theme: &Theme) -> rule::Style {
    rule::Style {
        color: Color::from_rgb8(57, 60, 69),
        ..rule::default(theme)
    }
}

pub fn action(_: &Theme, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered => Color::from_rgb8(82, 88, 102),
        button::Status::Pressed => Color::from_rgb8(54, 58, 68),
        _ => Color::from_rgb8(66, 70, 80),
    };
    button::Style {
        background: Some(background.into()),
        text_color: Color::WHITE,
        border: Border {
            radius: 6.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub fn theme() -> Theme {
    Theme::custom(
        "Hokus".into(),
        iced::theme::Palette {
            background: Color::from_rgb8(0x16, 0x18, 0x1d),
            text: text_color(),
            primary: blue(),
            success: Color::from_rgb8(0x30, 0xd1, 0x58),
            danger: Color::from_rgb8(0xff, 0x45, 0x3a),
        },
    )
}

pub fn card(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba8(
            0xff, 0xff, 0xff, 0.045,
        ))),
        border: Border {
            color: Color::from_rgba8(0xff, 0xff, 0xff, 0.08),
            width: 1.0,
            radius: 12.0.into(),
        },
        ..Default::default()
    }
}

pub fn key(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let mut style = action(theme, status);
        let hover = matches!(status, button::Status::Hovered);
        if selected {
            style.background = Some(
                if hover {
                    Color::from_rgb8(22, 107, 207)
                } else {
                    Color::from_rgb8(10, 87, 177)
                }
                .into(),
            );
        } else if !hover {
            style.background = Some(Color::from_rgb8(43, 47, 56).into());
            style.text_color = muted();
        }
        style.border = Border {
            radius: 7.0.into(),
            width: 1.0,
            color: if selected {
                Color::from_rgb8(83, 166, 255)
            } else {
                Color::from_rgb8(85, 89, 100)
            },
        };
        style
    }
}

pub fn segment(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, state| {
        let color = if selected {
            Color::from_rgb8(66, 70, 80)
        } else if matches!(state, button::Status::Hovered | button::Status::Pressed) {
            Color::from_rgb8(47, 51, 59)
        } else {
            Color::TRANSPARENT
        };
        button::Style {
            background: Some(color.into()),
            text_color: if selected { Color::WHITE } else { muted() },
            border: Border {
                radius: 7.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    }
}
