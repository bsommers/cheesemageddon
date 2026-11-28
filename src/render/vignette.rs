//! Cheap cinematic vignette: a full-screen radial alpha gradient above the world, below the HUD.
use bevy::prelude::*;

use crate::core::*;

#[derive(Component)]
pub struct Vignette;

pub struct VignettePlugin;
impl Plugin for VignettePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Playing), spawn_vignette.in_set(SpawnSet::Post));
    }
}

fn spawn_vignette(mut commands: Commands, existing: Query<(), With<Vignette>>) {
    if !existing.is_empty() { return; }
    commands.spawn((
        Vignette,
        Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() },
        BackgroundGradient::from(RadialGradient::new(
            UiPosition::CENTER,
            RadialGradientShape::ClosestCorner,
            vec![
                ColorStop::new(Color::srgba(0.0, 0.0, 0.0, 0.0), percent(52)),
                ColorStop::new(Color::srgba(0.0, 0.0, 0.0, 0.55), percent(100)),
            ],
        )),
        GlobalZIndex(1),
        Pickable::IGNORE,
        LevelEntity,
    ));
}
