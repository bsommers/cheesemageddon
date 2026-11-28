//! Menus & HUD for Cheesemageddon.
use bevy::prelude::*;
use crate::core::*;

mod hud;
mod menu;

/// Text shown as an on-screen interaction prompt (None = hidden). Written by gameplay modules.
#[derive(Resource, Default, Debug, Clone)]
pub struct InteractPrompt(pub Option<String>);

pub const YELLOW: Color = Color::srgb(1.0, 0.82, 0.05);
pub const BLACK: Color = Color::srgb(0.04, 0.04, 0.04);
pub const PANEL: Color = Color::srgba(0.04, 0.04, 0.04, 0.82);

/// Entities belonging to a menu-ish screen; despawned on leaving the state.
#[derive(Component)] pub struct ScreenUi;
/// Camera spawned by the UI so screens have something to render to.
#[derive(Component)] pub struct UiCam;

pub struct UiPlugin;
impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<InteractPrompt>();
        menu::build(app);
        hud::build(app);
    }
}

pub fn text(s: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (Text::new(s.into()), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(color))
}

/// Full-screen centered column root.
pub fn screen_root(bg: Color) -> impl Bundle {
    (
        Node {
            width: percent(100), height: percent(100),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center, justify_content: JustifyContent::Center,
            row_gap: px(16),
            ..default()
        },
        BackgroundColor(bg),
        GlobalZIndex(50),
        ScreenUi,
    )
}

/// Hazard-styled button bundle (add `observe(...)` by the caller).
pub fn hazard_button(label: &str) -> impl Bundle {
    (
        bevy::ui_widgets::Button,
        Node {
            width: px(260), height: px(56),
            border: UiRect::all(px(4)),
            justify_content: JustifyContent::Center, align_items: AlignItems::Center,
            ..default()
        },
        BorderColor::all(YELLOW),
        BackgroundColor(BLACK),
        children![text(label, 28.0, YELLOW)],
    )
}
