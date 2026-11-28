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

/// Seconds of Playing time before the screenshot (`--shot-wait`, default 4.5 / 7 with a shot camera).
pub fn shot_wait() -> f32 {
    arg("--shot-wait").and_then(|s| s.parse().ok()).unwrap_or(if arg("--shot-pos").is_some() || arg("--shot-target").is_some() { 7.0 } else { 4.5 })
}

#[derive(Component)]
struct ShotCam { which: String, dist: f32, side: f32, h: f32, lookh: f32 }

pub struct ShotCamPlugin;
impl Plugin for ShotCamPlugin {
    fn build(&self, app: &mut App) {
        let has = arg("--shot-pos").is_some() || arg("--shot-target").is_some();
        let nohud = std::env::args().any(|a| a == "--shot-nohud");
        if has { app.add_systems(Update, (spawn_shot_cam, follow_target).run_if(in_state(AppState::Playing))); }
        if nohud { app.add_systems(Update, hide_hud); }
    }
}

fn hide_hud(mut q: Query<&mut Visibility, (With<Node>, Without<ChildOf>, Without<super::vignette::Vignette>, Without<super::vignette::Grain>)>) {
    for mut v in &mut q { *v = Visibility::Hidden; }
}

#[allow(clippy::too_many_arguments)]
fn spawn_shot_cam(
    mut commands: Commands,
    time: Res<Time<Real>>,
    done: Query<(), With<ShotCam>>,
    mut cams: Query<(Entity, &mut Camera), With<Camera3d>>,
    jesse: Query<&GlobalTransform, With<Jesse>>,
    boss: Query<&GlobalTransform, With<Boss>>,
    enemies: Query<&GlobalTransform, With<Enemy>>,
    names: Query<(&Name, &GlobalTransform)>,
    spec: Res<LevelSpec>,
    mut t0: Local<Option<f32>>,
) {
    if !done.is_empty() { return; }
    let t0 = *t0.get_or_insert(time.elapsed_secs());
    if time.elapsed_secs() - t0 < (shot_wait() - 3.0).max(3.0) { return; } // let spawns / animations settle
    let (pos, look) = if let (Some(p), Some(l)) = (arg("--shot-pos").and_then(|s| v3(&s)), arg("--shot-look").and_then(|s| v3(&s))) {
        (p, l)
    } else {
        let which = arg("--shot-target").unwrap_or_default();
        let target = match which.as_str() {
            "jesse" => jesse.iter().next().map(|g| g.translation()).or(Some(spec.jesse_pos)),
            "boss" => boss.iter().next().map(|g| g.translation()),
            "enemy" => enemies.iter().nth(arg("--shot-index").and_then(|s| s.parse().ok()).unwrap_or(0)).map(|g| g.translation()),
            "fatniss" => names.iter().find(|(n, _)| n.as_str().contains("Fatniss")).map(|(_, g)| g.translation()),
            _ => None,
        };
        let Some(t) = target else { return };
        info!("shotcam: target {which} at {t:?}");
        let d: f32 = arg("--shot-dist").and_then(|s| s.parse().ok()).unwrap_or(4.5);
        let side: f32 = arg("--shot-side").and_then(|s| s.parse().ok()).unwrap_or(20.0f32).to_radians();
        (t + Vec3::new(side.sin() * d, 1.3, side.cos() * d), t + Vec3::Y * 1.0)
    };
    let fov: f32 = arg("--shot-fov").and_then(|s| s.parse().ok()).unwrap_or(55.0);
    for (e, mut c) in &mut cams { c.is_active = false; commands.entity(e).insert(Visibility::Hidden); }
    commands.spawn((
        ShotCam { which: arg("--shot-target").unwrap_or_default(), dist: arg("--shot-dist").and_then(|s| s.parse().ok()).unwrap_or(4.5), side: arg("--shot-side").and_then(|s| s.parse().ok()).unwrap_or(20.0f32).to_radians(), h: arg("--shot-h").and_then(|s| s.parse().ok()).unwrap_or(1.3), lookh: arg("--shot-lookh").and_then(|s| s.parse().ok()).unwrap_or(1.0) },
        Camera3d::default(),
        Hdr,
        Camera { order: 10, ..default() },
        Projection::Perspective(PerspectiveProjection { fov: fov.to_radians(), near: 0.05, ..default() }),
        Transform::from_translation(pos).looking_at(look, Vec3::Y),
        LevelEntity,
    ));
}

/// Keep a `--shot-target` camera framed on its (possibly moving) target.
fn follow_target(
    mut cam: Query<(&ShotCam, &mut Transform)>,
    jesse: Query<&GlobalTransform, With<Jesse>>,
    boss: Query<&GlobalTransform, With<Boss>>,
    enemies: Query<&GlobalTransform, With<Enemy>>,
    names: Query<(&Name, &GlobalTransform)>,
) {
    for (sc, mut tf) in &mut cam {
        let target = match sc.which.as_str() {
            "jesse" => jesse.iter().next().map(|g| g.translation()),
            "boss" => boss.iter().next().map(|g| g.translation()),
            "enemy" => enemies.iter().nth(arg("--shot-index").and_then(|s| s.parse().ok()).unwrap_or(0)).map(|g| g.translation()),
            "fatniss" => names.iter().find(|(n, _)| n.as_str().contains("Fatniss")).map(|(_, g)| g.translation()),
            _ => None,
        };
        if let Some(t) = target {
            *tf = Transform::from_translation(t + Vec3::new(sc.side.sin() * sc.dist, sc.h, sc.side.cos() * sc.dist)).looking_at(t + Vec3::Y * sc.lookh, Vec3::Y);
        }
    }
}
