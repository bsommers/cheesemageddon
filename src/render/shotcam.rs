//! Extra screenshot vantage points (dev tooling for `--shot`):
//!   --shot-pos x,y,z --shot-look x,y,z [--shot-fov deg]   explicit camera
//!   --shot-target jesse|boss|enemy|fatniss [--shot-dist d] [--shot-side deg]   frame a character
//!   --shot-nohud                                           hide the UI
use bevy::{camera::Hdr, prelude::*};

use crate::core::*;

fn arg(name: &str) -> Option<String> {
    let a: Vec<String> = std::env::args().collect();
    a.iter().position(|x| x == name).and_then(|i| a.get(i + 1).cloned())
}
fn v3(s: &str) -> Option<Vec3> {
    let p: Vec<f32> = s.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    (p.len() == 3).then(|| Vec3::new(p[0], p[1], p[2]))
}

#[derive(Component)]
struct ShotCam;

pub struct ShotCamPlugin;
impl Plugin for ShotCamPlugin {
    fn build(&self, app: &mut App) {
        let has = arg("--shot-pos").is_some() || arg("--shot-target").is_some();
        let nohud = std::env::args().any(|a| a == "--shot-nohud");
        if has { app.add_systems(Update, spawn_shot_cam.run_if(in_state(AppState::Playing))); }
        if nohud { app.add_systems(Update, hide_hud); }
    }
}

fn hide_hud(mut q: Query<&mut Visibility, (With<Node>, Without<ChildOf>)>) {
    for mut v in &mut q { *v = Visibility::Hidden; }
}

#[allow(clippy::too_many_arguments)]
fn spawn_shot_cam(
    mut commands: Commands,
    time: Res<Time<Real>>,
    done: Query<(), With<ShotCam>>,
    mut cams: Query<&mut Camera, With<Camera3d>>,
    jesse: Query<&GlobalTransform, With<Jesse>>,
    boss: Query<&GlobalTransform, With<Boss>>,
    enemies: Query<&GlobalTransform, With<Enemy>>,
    names: Query<(&Name, &GlobalTransform)>,
    spec: Res<LevelSpec>,
    mut t0: Local<Option<f32>>,
) {
    if !done.is_empty() { return; }
    let t0 = *t0.get_or_insert(time.elapsed_secs());
    if time.elapsed_secs() - t0 < 3.0 { return; } // let spawns / animations settle
    let (pos, look) = if let (Some(p), Some(l)) = (arg("--shot-pos").and_then(|s| v3(&s)), arg("--shot-look").and_then(|s| v3(&s))) {
        (p, l)
    } else {
        let which = arg("--shot-target").unwrap_or_default();
        let target = match which.as_str() {
            "jesse" => jesse.iter().next().map(|g| g.translation()).or(Some(spec.jesse_pos)),
            "boss" => boss.iter().next().map(|g| g.translation()),
            "enemy" => enemies.iter().next().map(|g| g.translation()),
            "fatniss" => names.iter().find(|(n, _)| n.as_str().contains("Fatniss")).map(|(_, g)| g.translation()),
            _ => None,
        };
        let Some(t) = target else { return };
        let d: f32 = arg("--shot-dist").and_then(|s| s.parse().ok()).unwrap_or(4.5);
        let side: f32 = arg("--shot-side").and_then(|s| s.parse().ok()).unwrap_or(20.0f32).to_radians();
        (t + Vec3::new(side.sin() * d, 1.3, side.cos() * d), t + Vec3::Y * 1.0)
    };
    let fov: f32 = arg("--shot-fov").and_then(|s| s.parse().ok()).unwrap_or(55.0);
    for mut c in &mut cams { c.is_active = false; }
    commands.spawn((
        ShotCam,
        Camera3d::default(),
        Hdr,
        Camera { order: 10, ..default() },
        Projection::Perspective(PerspectiveProjection { fov: fov.to_radians(), near: 0.05, ..default() }),
        Transform::from_translation(pos).looking_at(look, Vec3::Y),
        LevelEntity,
    ));
}
