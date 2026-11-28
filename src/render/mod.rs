//! Render & photoreal pipeline: camera post stack, per-level look presets, optional Solari ray tracing, `--shot`.
use bevy::{
    anti_alias::taa::TemporalAntiAliasing,
    camera::{CameraMainTextureUsages, Exposure, Hdr},
    core_pipeline::tonemapping::Tonemapping,
    light::{VolumetricFog, VolumetricLight},
    pbr::{
        DistanceFog, FogFalloff, ScreenSpaceAmbientOcclusion,
        ScreenSpaceAmbientOcclusionQualityLevel,
    },
    post_process::{bloom::Bloom, motion_blur::MotionBlur},
    prelude::*,
    render::{
        render_resource::TextureUsages,
        renderer::RenderDevice,
        view::{
            ColorGrading,
            screenshot::{Screenshot, save_to_disk},
        },
    },
    solari::prelude::{SolariLighting, SolariPlugins},
};

use crate::core::*;

/// Opt-out marker: cameras with this (e.g. portrait/render-to-texture cams) get no post stack.
#[derive(Component)]
pub struct NoPostFx;

/// Per-level atmosphere/lighting. Levels may overwrite this resource (or call `apply_preset`) after
/// `OnEnter(Playing)`; a default for the active `LevelId` is installed automatically before `SpawnSet::Level`.
#[derive(Resource, Clone, Debug)]
pub struct LookPreset {
    pub sun_dir: Vec3,
    pub sun_color: Color,
    pub illuminance: f32,
    pub ambient: Color,
    pub fog_color: Color,
    pub fog_density: f32,
    pub exposure: f32, // EV100
}

impl Default for LookPreset {
    fn default() -> Self { Self::desert() }
}

impl LookPreset {
    pub fn desert() -> Self {
        Self {
            sun_dir: Vec3::new(-0.5, -0.6, -0.4).normalize(),
            sun_color: Color::srgb(1.0, 0.82, 0.58),
            illuminance: 28_000.0,
            ambient: Color::srgb(0.75, 0.62, 0.45),
            fog_color: Color::srgb(0.72, 0.6, 0.42),
            fog_density: 0.012,
            exposure: 12.5,
        }
    }
    pub fn bunker() -> Self {
        Self {
            sun_dir: Vec3::new(0.2, -1.0, 0.1).normalize(),
            sun_color: Color::srgb(0.55, 0.9, 0.55),
            illuminance: 600.0,
            ambient: Color::srgb(0.25, 0.4, 0.3),
            fog_color: Color::srgb(0.06, 0.1, 0.07),
            fog_density: 0.035,
            exposure: 8.0,
        }
    }
    pub fn city() -> Self {
        Self {
            sun_dir: Vec3::new(-0.3, -0.35, 0.6).normalize(),
            sun_color: Color::srgb(0.95, 0.5, 0.35),
            illuminance: 9_000.0,
            ambient: Color::srgb(0.35, 0.3, 0.4),
            fog_color: Color::srgb(0.3, 0.22, 0.25),
            fog_density: 0.02,
            exposure: 11.0,
        }
    }
    pub fn for_level(l: LevelId) -> Self {
        match l { LevelId::Desert => Self::desert(), LevelId::Bunker => Self::bunker(), LevelId::City => Self::city() }
    }
}

/// Helper for levels: set the look in one call.
pub fn apply_preset(preset: &mut LookPreset, new: LookPreset) { *preset = new; }

/// Ray-tracing state. `available` = Solari plugins loaded and GPU supports them.
#[derive(Resource, Default)]
pub struct RtState { pub available: bool, pub enabled: bool }

/// Fallback sun spawned only if no level provides a DirectionalLight.
#[derive(Component)]
struct RenderSun;

#[derive(Resource)]
struct ShotRequest { path: String, timer: Timer, wall: Timer, taken: bool, exit_timer: Timer }

pub struct RenderPlugin;

impl Plugin for RenderPlugin {
    fn build(&self, app: &mut App) {
        let args: Vec<String> = std::env::args().collect();
        let want_rt = args.iter().any(|a| a == "--rt") && !args.iter().any(|a| a == "--no-rt");
        // SolariPlugins switches the whole renderer to deferred, so only load them when asked for.
        if want_rt { app.add_plugins(SolariPlugins); }
        app.insert_resource(RtState { available: false, enabled: want_rt })
            .init_resource::<LookPreset>()
            .insert_resource(GlobalAmbientLight::default())
            .insert_resource(ClearColor(Color::srgb(0.5, 0.5, 0.5)))
            .add_observer(attach_camera_stack)
            .add_systems(Startup, detect_rt)
            .add_systems(OnEnter(AppState::Playing), select_preset.before(SpawnSet::Level))
            .add_systems(Update, (ensure_sun, apply_look, toggle_rt, sync_rt_cameras).chain());

        if let Some(i) = args.iter().position(|a| a == "--shot") {
            let path = args.get(i + 1).cloned().unwrap_or_else(|| "out/render.png".into());
            app.insert_resource(ShotRequest {
                path,
                timer: Timer::from_seconds(3.0, TimerMode::Once),
                wall: Timer::from_seconds(8.0, TimerMode::Once),
                taken: false,
                exit_timer: Timer::from_seconds(1.5, TimerMode::Once),
            })
            .add_systems(Update, shot_system);
        }
    }
}

fn detect_rt(device: Option<Res<RenderDevice>>, mut rt: ResMut<RtState>) {
    let supported = device
        .map(|d| d.features().contains(SolariPlugins::required_wgpu_features()))
        .unwrap_or(false);
    // Plugins are only added with --rt, so `enabled` doubles as "plugins present".
    if rt.enabled && !supported {
        warn!("Ray tracing requested but GPU/device lacks required wgpu features; falling back to raster (SSAO/TAA/fog).");
        rt.enabled = false;
    }
    rt.available = supported && rt.enabled;
    info!("render: ray tracing {}", if rt.enabled { "ON" } else { "OFF" });
}

fn attach_camera_stack(
    add: On<Add<Camera3d>>,
    q: Query<Has<NoPostFx>>,
    rt: Res<RtState>,
    preset: Res<LookPreset>,
    mut commands: Commands,
) {
    if q.get(add.entity).unwrap_or(true) { return; }
    let mut e = commands.entity(add.entity);
    e.insert((
        Hdr,
        Msaa::Off,
        Tonemapping::AgX,
        Bloom::NATURAL,
        Exposure { ev100: preset.exposure },
        ColorGrading {
            global: bevy::render::view::ColorGradingGlobal { post_saturation: 1.05, ..default() },
            ..default()
        },
        fog_for(&preset),
        VolumetricFog { ambient_intensity: 0.0, ..default() },
        MotionBlur { shutter_angle: 0.25, samples: 2 },
    ));
    if rt.enabled {
        e.insert((
            CameraMainTextureUsages::default().with(TextureUsages::STORAGE_BINDING),
            SolariLighting::default(),
        ));
    } else {
        e.insert((
            ScreenSpaceAmbientOcclusion {
                quality_level: ScreenSpaceAmbientOcclusionQualityLevel::High,
                ..default()
            },
            TemporalAntiAliasing::default(),
        ));
    }
}

fn fog_for(p: &LookPreset) -> DistanceFog {
    DistanceFog {
        color: p.fog_color,
        directional_light_color: p.sun_color.with_alpha(0.4),
        directional_light_exponent: 30.0,
        falloff: FogFalloff::ExponentialSquared { density: p.fog_density },
    }
}

fn select_preset(level: Res<LevelId>, mut preset: ResMut<LookPreset>) {
    *preset = LookPreset::for_level(*level);
}

fn ensure_sun(mut commands: Commands, suns: Query<Entity, With<DirectionalLight>>, own: Query<Entity, With<RenderSun>>) {
    let others = suns.iter().any(|e| !own.contains(e));
    if others {
        for e in &own { commands.entity(e).despawn(); }
    } else if suns.is_empty() {
        commands.spawn((RenderSun, DirectionalLight { shadow_maps_enabled: true, ..default() }, Transform::default()));
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_look(
    preset: Res<LookPreset>,
    rt: Res<RtState>,
    mut commands: Commands,
    mut suns: Query<(Entity, &mut DirectionalLight, &mut Transform, Has<VolumetricLight>)>,
    mut ambient: ResMut<GlobalAmbientLight>,
    mut cams: Query<(&mut DistanceFog, &mut Exposure), With<Camera3d>>,
    mut clear: ResMut<ClearColor>,
    mut seen: Local<(usize, usize)>,
) {
    let now = (suns.iter().count(), cams.iter().count());
    let new_things = now != *seen;
    *seen = now;
    if !preset.is_changed() && !new_things && !rt.is_changed() { return; }
    for (e, mut l, mut t, vol) in &mut suns {
        l.color = preset.sun_color;
        l.illuminance = preset.illuminance;
        l.shadow_maps_enabled = !rt.enabled; // Solari replaces shadow maps
        *t = Transform::from_translation(t.translation).looking_to(preset.sun_dir, Vec3::Y);
        if !vol { commands.entity(e).insert(VolumetricLight); }
    }
    ambient.color = preset.ambient;
    ambient.brightness = if rt.enabled { 0.0 } else { 120.0 };
    clear.0 = preset.fog_color;
    for (mut fog, mut exp) in &mut cams {
        *fog = fog_for(&preset);
        exp.ev100 = preset.exposure;
    }
}

fn toggle_rt(keys: Res<ButtonInput<KeyCode>>, mut rt: ResMut<RtState>, device: Option<Res<RenderDevice>>) {
    if !keys.just_pressed(KeyCode::F1) { return; }
    let supported = device.map(|d| d.features().contains(SolariPlugins::required_wgpu_features())).unwrap_or(false);
    if !rt.available && !supported {
        warn!("F1: ray tracing unavailable (GPU lacks features, or launch with --rt).");
        return;
    }
    rt.available = true;
    rt.enabled = !rt.enabled;
    info!("F1: ray tracing {}", if rt.enabled { "ON" } else { "OFF" });
}

/// Keep cameras' Solari/raster components consistent with `RtState`.
fn sync_rt_cameras(
    rt: Res<RtState>,
    mut commands: Commands,
    cams: Query<(Entity, Has<SolariLighting>), (With<Camera3d>, Without<NoPostFx>)>,
) {
    if !rt.is_changed() { return; }
    for (e, has) in &cams {
        let mut c = commands.entity(e);
        if rt.enabled && !has {
            c.insert((CameraMainTextureUsages::default().with(TextureUsages::STORAGE_BINDING), SolariLighting::default()))
                .remove::<(ScreenSpaceAmbientOcclusion, TemporalAntiAliasing)>();
        } else if !rt.enabled && has {
            c.remove::<SolariLighting>().insert((
                ScreenSpaceAmbientOcclusion::default(),
                TemporalAntiAliasing::default(),
            ));
        }
    }
}

fn shot_system(
    time: Res<Time>,
    state: Res<State<AppState>>,
    mut req: ResMut<ShotRequest>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    if req.taken {
        req.exit_timer.tick(time.delta());
        if req.exit_timer.is_finished() && std::path::Path::new(&req.path).exists() {
            exit.write(AppExit::Success);
        } else if req.exit_timer.elapsed_secs() > 10.0 {
            exit.write(AppExit::error());
        }
        return;
    }
    req.wall.tick(time.delta());
    if *state.get() == AppState::Playing { req.timer.tick(time.delta()); }
    if req.timer.is_finished() || req.wall.is_finished() {
        if let Some(parent) = std::path::Path::new(&req.path).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(req.path.clone()));
        req.taken = true;
    }
}
