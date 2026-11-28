//! Jesse the Grey: caged in radioactive cheese; hold E for 3s nearby to free her.
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;
use crate::core::*;

pub struct JessePlugin;

pub const HOLD_TIME: f32 = 3.0;
pub const INTERACT_RANGE: f32 = 3.0;
pub const SAFETY_DRAIN_PER_SEC: f32 = 0.4; // of 100
pub const OUTRO_DELAY: f32 = 3.0;
const MODEL: &str = "models/jesse.glb";
const MODEL_SCALE: f32 = 0.3; // ~4.5m bind-pose length -> ~1.35m cat
const CAGE_R: f32 = 1.15;

// ---- pure math ----

/// Advance hold progress: rises while holding in range, decays otherwise.
pub fn hold_progress(prev: f32, dt: f32, holding: bool, in_range: bool) -> f32 {
    if holding && in_range { (prev + dt).min(HOLD_TIME) } else { (prev - dt * 2.0).max(0.0) }
}
pub fn safety_after(prev: f32, dt: f32) -> f32 { (prev - SAFETY_DRAIN_PER_SEC * dt).max(0.0) }
pub fn can_interact(dist: f32, boss_alive: bool, freed: bool) -> bool { !freed && !boss_alive && dist <= INTERACT_RANGE }

// ---- state ----

/// Exposed for the HUD.
#[derive(Resource)]
pub struct JesseState { pub safety: f32, pub hold: f32, pub freed: bool, pub outro_timer: f32, pub completed: bool }
impl Default for JesseState { fn default() -> Self { Self { safety: 100.0, hold: 0.0, freed: false, outro_timer: 0.0, completed: false } } }

#[derive(Component)] struct JesseAnim { graph: Handle<AnimationGraph>, idle: AnimationNodeIndex, special: AnimationNodeIndex }
#[derive(Component)] struct CageBlock;
#[derive(Component)] struct JesseCageGlow;

impl Plugin for JessePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<JesseRescued>().add_message::<LevelComplete>().add_message::<PlaySfx>()
            .init_resource::<JesseState>()
            .add_systems(OnEnter(AppState::Playing), spawn_jesse.in_set(SpawnSet::Entities))
            .add_systems(Update, (drain_and_pulse, rescue).run_if(in_state(AppState::Playing)));
    }
}

fn spawn_jesse(
    mut commands: Commands, spec: Res<LevelSpec>, assets: Res<AssetServer>,
    mut graphs: ResMut<Assets<AnimationGraph>>, mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>, mut state: ResMut<JesseState>,
) {
    *state = JesseState::default();
    let clip = |i: usize| assets.load(GltfAssetLabel::Animation(i).from_asset(MODEL));
    // glTF animations: 0 idle, 1 outro, 2 special, 3 summon_intro
    let (graph, nodes) = AnimationGraph::from_clips([clip(0), clip(2)]);
    let anim = JesseAnim { graph: graphs.add(graph), idle: nodes[0], special: nodes[1] };

    let cheese_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.5, 0.58, 0.14), emissive: crate::render::mats::glow(0.05, 0.22, 0.02),
        perceptual_roughness: 0.3, reflectance: 0.6, clearcoat: 0.5, ..default()
    });
    let orange_mat = mats.add(StandardMaterial {
        base_color: Color::srgb(0.62, 0.32, 0.06), emissive: crate::render::mats::glow(0.15, 0.06, 0.0),
        perceptual_roughness: 0.4, ..default()
    });
    let hole_mat = mats.add(StandardMaterial { base_color: Color::srgb(0.1, 0.12, 0.02), perceptual_roughness: 1.0, ..default() });
    let bar = meshes.add(Cylinder::new(0.03, 1.6));
    let ring = meshes.add(Torus::new(CAGE_R - 0.035, CAGE_R + 0.035));
    let slab = meshes.add(Cylinder::new(1.28, 0.16));
    let hole = meshes.add(Sphere::new(0.13));
    let _ = (&cheese_mat, &orange_mat);

    commands.spawn((
        Jesse, LevelEntity, anim,
        Transform::from_translation(spec.jesse_pos).with_rotation(Quat::from_rotation_y(0.0)), Visibility::default(),
    )).with_children(|c| {
        c.spawn((
            WorldAssetRoot(assets.load(GltfAssetLabel::Scene(0).from_asset(MODEL))),
            Transform::from_xyz(0.0, 0.04, 0.0).with_rotation(Quat::from_rotation_y(std::f32::consts::PI)).with_scale(Vec3::splat(MODEL_SCALE)),
        )).observe(start_idle);
        // Cage: radioactive-cheese bars with real gaps so the cat is visible, cheese rings and a holey cheese roof.
        let n = 20;
        for i in 0..n {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            let m = if i % 2 == 0 { cheese_mat.clone() } else { orange_mat.clone() };
            c.spawn((CageBlock, Mesh3d(bar.clone()), MeshMaterial3d(m), Transform::from_xyz(a.cos() * CAGE_R, 0.8, a.sin() * CAGE_R)));
        }
        for y in [0.06f32, 0.8, 1.58] {
            c.spawn((CageBlock, Mesh3d(ring.clone()), MeshMaterial3d(orange_mat.clone()),
                Transform::from_xyz(0.0, y, 0.0)));
        }
        c.spawn((CageBlock, Mesh3d(slab.clone()), MeshMaterial3d(cheese_mat.clone()), Transform::from_xyz(0.0, 1.7, 0.0)))
            .with_children(|b| {
                for k in 0..6 {
                    let a = k as f32 * 1.05;
                    b.spawn((Mesh3d(hole.clone()), MeshMaterial3d(hole_mat.clone()), Transform::from_xyz(a.cos() * 0.7, 0.08, a.sin() * 0.7).with_scale(Vec3::new(1.0, 0.4, 1.0))));
                }
            });
        c.spawn((JesseCageGlow, PointLight { color: Color::srgb(0.5, 1.0, 0.3), intensity: 3_000.0, range: 4.0, ..default() },
            Transform::from_xyz(0.0, 0.5, 0.0)));
        // Hero lighting: warm key from the front (the player's side), cold rim from behind, sodium bounce from below.
        c.spawn((SpotLight { color: Color::srgb(1.0, 0.82, 0.62), intensity: 9_000_000.0, range: 16.0, outer_angle: 0.55, inner_angle: 0.3, shadow_maps_enabled: false, ..default() },
            Transform::from_xyz(2.6, 3.4, 3.4).looking_at(Vec3::new(0.0, 0.6, 0.0), Vec3::Y)));
        c.spawn((SpotLight { color: Color::srgb(0.5, 0.7, 1.0), intensity: 1_200_000.0, range: 16.0, outer_angle: 0.6, inner_angle: 0.3, shadow_maps_enabled: false, ..default() },
            Transform::from_xyz(-2.4, 3.0, -3.2).looking_at(Vec3::new(0.0, 0.7, 0.0), Vec3::Y)));
    });
}

fn start_idle(
    ev: On<WorldInstanceReady>, mut commands: Commands, parents: Query<&ChildOf>, anims: Query<&JesseAnim>,
    children: Query<&Children>, mut players: Query<&mut AnimationPlayer>,
    mat_q: Query<&MeshMaterial3d<StandardMaterial>>, mut mats: ResMut<Assets<StandardMaterial>>,
) {
    // Photoreal pass: drop the translucent "summon" aura/wisp shells, kill the baked teal emissive on fur/skin,
    // keep the eyes glowing, and give the coat a soft matte response.
    for d in children.iter_descendants(ev.entity) {
        let Ok(m) = mat_q.get(d) else { continue };
        let Some(mut mat) = mats.get_mut(&m.0) else { continue };
        if matches!(mat.alpha_mode, AlphaMode::Blend | AlphaMode::Add) {
            commands.entity(d).insert(Visibility::Hidden);
        } else if mat.perceptual_roughness > 0.5 {
            mat.emissive = LinearRgba::BLACK;
            mat.base_color = Color::linear_rgb(3.6, 2.1, 1.1);
            mat.emissive_texture = None;
            mat.perceptual_roughness = 0.85;
            mat.reflectance = 0.3;
        }
    }
    // Find the Jesse root (ancestor of the scene root) holding the JesseAnim.
    let Some(root) = std::iter::successors(Some(ev.entity), |e| parents.get(*e).ok().map(|p| p.parent()))
        .find(|e| anims.contains(*e)) else { return };
    let Ok(a) = anims.get(root) else { return };
    for d in children.iter_descendants(ev.entity) {
        if let Ok(mut p) = players.get_mut(d) {
            p.play(a.idle).repeat();
            commands.entity(d).insert(AnimationGraphHandle(a.graph.clone()));
        }
    }
}

fn drain_and_pulse(
    time: Res<Time>, mut state: ResMut<JesseState>, mut lights: Query<&mut PointLight, With<JesseCageGlow>>,
) {
    if state.freed { return; }
    state.safety = safety_after(state.safety, time.delta_secs());
    let pulse = 1.0 + 0.3 * (time.elapsed_secs() * 3.0).sin();
    for mut l in &mut lights { l.intensity = 3_000.0 * pulse; }
}

#[allow(clippy::too_many_arguments)]
fn rescue(
    mut commands: Commands, time: Res<Time>, keys: Res<ButtonInput<KeyCode>>, spec: Res<LevelSpec>,
    mut state: ResMut<JesseState>, player: Query<&Transform, With<Player>>,
    jesse: Query<(Entity, &Transform, &JesseAnim), With<Jesse>>, boss: Query<(), With<Boss>>,
    cage: Query<Entity, Or<(With<CageBlock>, With<JesseCageGlow>)>>,
    children: Query<&Children>, mut players: Query<&mut AnimationPlayer>,
    mut rescued: MessageWriter<JesseRescued>, mut done: MessageWriter<LevelComplete>, mut sfx: MessageWriter<PlaySfx>,
    mut prompt: ResMut<crate::ui::InteractPrompt>,
) {
    let Ok((je, jtf, anim)) = jesse.single() else { return };
    let dt = time.delta_secs();

    if state.freed {
        if prompt.0.is_some() { prompt.0 = None; }
        if !state.completed && spec.boss_pos.is_none() {
            state.outro_timer += dt;
            if state.outro_timer >= OUTRO_DELAY {
                state.completed = true;
                done.write(LevelComplete);
            }
        }
        return;
    }

    let Ok(ptf) = player.single() else { return };
    let dist = ptf.translation.distance(jtf.translation);
    let ok = can_interact(dist, !boss.is_empty(), false);
    let want = if dist > INTERACT_RANGE { None }
        else if !boss.is_empty() { Some("Defeat Perring Parkway Pete first".to_string()) }
        else { Some("Hold E to free Jesse".to_string()) };
    if prompt.0 != want { prompt.0 = want; }
    state.hold = hold_progress(state.hold, dt, keys.pressed(KeyCode::KeyE), ok);
    if state.hold < HOLD_TIME { return; }

    state.freed = true;
    state.safety = 100.0;
    rescued.write(JesseRescued);
    sfx.write(PlaySfx(Sfx::Rescue));
    for c in &cage { commands.entity(c).despawn(); }
    for d in children.iter_descendants(je) {
        if let Ok(mut p) = players.get_mut(d) {
            p.stop_all();
            p.play(anim.special);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn hold_rises_and_caps() {
        let mut p = 0.0;
        for _ in 0..100 { p = hold_progress(p, 0.05, true, true); }
        assert_eq!(p, HOLD_TIME);
    }
    #[test] fn hold_decays_when_released_or_out_of_range() {
        assert!(hold_progress(1.0, 0.1, false, true) < 1.0);
        assert!(hold_progress(1.0, 0.1, true, false) < 1.0);
        assert_eq!(hold_progress(0.05, 1.0, false, false), 0.0);
    }
    #[test] fn safety_drains_to_zero() { assert_eq!(safety_after(0.1, 10.0), 0.0); assert!(safety_after(100.0, 1.0) < 100.0); }
    #[test] fn interact_rules() {
        assert!(can_interact(1.0, false, false));
        assert!(!can_interact(1.0, true, false));
        assert!(!can_interact(5.0, false, false));
        assert!(!can_interact(1.0, false, true));
    }
}
