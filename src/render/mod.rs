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
    anti_alias::contrast_adaptive_sharpening::ContrastAdaptiveSharpening,
    post_process::{bloom::Bloom, dof::{DepthOfField, DepthOfFieldMode}, effect_stack::{ChromaticAberration, Vignette as PostVignette}, motion_blur::MotionBlur},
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

pub mod mats;
pub mod props;
pub mod procvm;
pub mod sky;
mod bench;
mod shotcam;
mod vignette;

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
    /// Equirect HDRI (relative to assets/) used for Skybox + image based lighting. None = flat ambient only.
    pub sky_hdr: Option<&'static str>,
    pub sky_yaw: f32,
    pub sky_brightness: f32,
    pub env_intensity: f32,
    pub sky_clamp: f32,
    /// Synthetic sun disc/glow added to the sky (0 = none); horizon colour multiplier.
    pub sky_sun_gain: f32,
    pub sky_tint: Vec3,
    /// Aim the directional light along the HDRI's sun.
    pub sun_from_sky: bool,
    /// Minimum sun elevation (sin) when taking the sun from the sky.
    pub sun_min_elev: Option<f32>,
    /// Ambient brightness used when an HDRI provides IBL.
    pub ambient_brightness: f32,
    pub saturation: f32,
    pub contrast: f32,
    pub temperature: f32,
    /// Post-FX grade (additive fields): tint (green-magenta), shadow lift/highlight gain, film grain, lateral CA, vignette, DoF aperture (f-stops, 0 = off).
    pub tint: f32,
    pub shadow_gamma: f32,
    /// Midtone gamma (>1 brightens). Use this instead of `shadow_gamma` for the desert: a shadows-section gamma produces hard, posterised grey patches on lit terrain.
    pub midtone_gamma: f32,
    pub highlight_gain: f32,
    pub grain: f32,
    /// Camera motion blur (full-screen cost; off on the overdraw-heavy city).
    pub motion_blur: bool,
    pub chroma: f32,
    pub vignette: f32,
    pub dof_aperture: f32,
}

impl Default for LookPreset {
    fn default() -> Self { Self::desert() }
}

impl LookPreset {
    fn neutral() -> Self {
        Self {
            sun_dir: Vec3::new(-0.5, -0.6, -0.4).normalize(),
            sun_color: Color::WHITE,
            illuminance: 10_000.0,
            ambient: Color::WHITE,
            fog_color: Color::srgb(0.5, 0.5, 0.5),
            fog_density: 0.005,
            exposure: 12.0,
            sky_hdr: None,
            sky_yaw: 0.0,
            sky_brightness: 4000.0,
            env_intensity: 4000.0,
            sky_clamp: 400.0,
            sky_sun_gain: 0.0,
            sky_tint: Vec3::ONE,
            sun_from_sky: false,
            sun_min_elev: None,
            ambient_brightness: 30.0,
            saturation: 1.05,
            contrast: 1.0,
            temperature: 0.0,
            tint: 0.0,
            shadow_gamma: 1.0,
            midtone_gamma: 1.0,
            highlight_gain: 1.0,
            grain: 0.03,
            motion_blur: true,
            chroma: 0.006,
            vignette: 0.35,
            dof_aperture: 2.8,
        }
    }
    pub fn desert() -> Self {
        Self {
            // HDRI (Poly Haven goegap, clear midday): the sun direction is taken from the sky so shadows match the disc.
            sun_dir: Vec3::new(-0.42, -0.73, 0.53).normalize(),
            sun_color: Color::srgb(1.0, 0.94, 0.84),
            illuminance: 100_000.0,
            sky_sun_gain: 0.0,
            sky_tint: Vec3::new(0.96, 0.96, 1.0),
            ambient: Color::srgb(0.6, 0.68, 0.85),
            fog_color: Color::srgb(0.78, 0.79, 0.84),
            fog_density: 0.00052,
            exposure: 13.7,
            sky_hdr: Some("textures/sky/desert_midday.hdr"),
            sky_yaw: 0.0,
            sky_brightness: 14000.0,
            env_intensity: 11000.0,
            sun_from_sky: true,
            ambient_brightness: 14.0,
            saturation: 1.0,
            contrast: 1.2,
            temperature: 0.0,
            ..Self::neutral()
        }
    }
    pub fn bunker() -> Self {
        Self {
            sun_dir: Vec3::new(0.2, -1.0, 0.1).normalize(),
            sun_color: Color::srgb(0.55, 0.9, 0.55),
            illuminance: 0.0,
            ambient: Color::srgb(0.5, 0.58, 0.62),
            fog_color: Color::srgb(0.035, 0.05, 0.055),
            fog_density: 0.006,
            exposure: 8.0,
            sky_hdr: Some("textures/sky/dim_indoor.hdr"),
            sky_brightness: 0.0,
            env_intensity: 200.0,
            ambient_brightness: 2.0,
            saturation: 0.92,
            contrast: 1.15,
            temperature: -0.02,
            ..Self::neutral()
        }
    }
    pub fn datacenter() -> Self {
        Self {
            sun_dir: Vec3::new(0.0, -1.0, 0.1).normalize(),
            sun_color: Color::srgb(0.6, 0.75, 1.0),
            illuminance: 0.0,
            ambient: Color::srgb(0.3, 0.36, 0.5),
            fog_color: Color::srgb(0.045, 0.07, 0.12),
            fog_density: 0.008,
            exposure: 9.0,
            sky_hdr: Some("textures/sky/dim_indoor.hdr"),
            sky_brightness: 0.0,
            env_intensity: 140.0,
            ambient_brightness: 3.0,
            saturation: 1.05,
            contrast: 1.0,
            ..Self::neutral()
        }
    }
    pub fn city() -> Self {
        Self {
            sun_dir: Vec3::new(0.12, -0.32, 0.94).normalize(),
            sun_color: Color::srgb(1.0, 0.58, 0.28),
            illuminance: 70_000.0,
            sky_sun_gain: 250.0,
            sky_tint: Vec3::new(1.45, 0.98, 0.72),
            ambient: Color::srgb(0.45, 0.55, 0.8),
            fog_color: Color::srgb(0.33, 0.38, 0.47),
            fog_density: 0.0048,
            exposure: 13.7,
            sky_hdr: Some("textures/sky/city_clear.hdr"),
            sky_brightness: 5200.0,
            env_intensity: 3600.0,
            sun_from_sky: false,
            ambient_brightness: 16.0,
            saturation: 1.1,
            contrast: 1.18,
            ..Self::neutral()
        }
    }
    /// Mouldor: Mount Cheddoom. Fiery ash sky (procedural HDRI, tools/gen_volcano_sky.py), furnace-red fog, dim orange key light.
    pub fn volcano() -> Self {
        Self {
            sun_dir: Vec3::new(0.25, -0.62, -0.74).normalize(),
            sun_color: Color::srgb(1.0, 0.45, 0.18),
            illuminance: 9_000.0,
            sky_sun_gain: 0.0,
            ambient: Color::srgb(0.9, 0.38, 0.2),
            fog_color: Color::srgb(0.26, 0.06, 0.025),
            fog_density: 0.0014,
            exposure: 12.2,
            sky_hdr: Some("textures/sky/volcano_fire.hdr"),
            sky_brightness: 1100.0,
            env_intensity: 1500.0,
            sun_from_sky: false,
            ambient_brightness: 10.0,
            saturation: 1.08,
            contrast: 1.15,
            ..Self::neutral()
        }
    }
    pub fn for_level(l: LevelId) -> Self {
        match l { LevelId::Desert => Self::desert(), LevelId::Bunker => Self::bunker(), LevelId::Datacenter => Self::datacenter(), LevelId::City => Self::city(), LevelId::Volcano => Self::volcano() }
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
            .add_plugins((sky::SkyPlugin, shotcam::ShotCamPlugin, bench::BenchPlugin, vignette::VignettePlugin))
            .add_observer(attach_camera_stack)
            .add_systems(Startup, detect_rt)
            .add_systems(OnEnter(AppState::Playing), select_preset.before(SpawnSet::Level))
            .add_systems(Update, (unlit_no_shadow, cap_lights, cap_meshes, ensure_sun, apply_look, toggle_rt, sync_rt_cameras).chain());

        if let Some(i) = args.iter().position(|a| a == "--shot") {
            let path = args.get(i + 1).cloned().unwrap_or_else(|| "out/render.png".into());
            app.insert_resource(ShotRequest {
                path,
                timer: Timer::from_seconds(shotcam::shot_wait(), TimerMode::Once),
                wall: Timer::from_seconds(shotcam::shot_wait() + 20.0, TimerMode::Once),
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
        grading_for(&preset),
        fog_for(&preset),
    ));
    if !off("NOVOL") { e.insert(VolumetricFog { ambient_intensity: 0.0, ..default() }); }
    if !off("NOMB") && preset.motion_blur { e.insert(MotionBlur { shutter_angle: 0.25, samples: 2 }); }
    if !off("NOPOST") {
        e.insert((
            ChromaticAberration { intensity: preset.chroma, max_samples: 6, ..default() },
            PostVignette { intensity: preset.vignette, radius: 0.62, smoothness: 0.6, roundness: 1.0, ..default() },
        ));
        if !off("NODOF") && preset.dof_aperture > 0.0 {
            e.insert(DepthOfField { mode: DepthOfFieldMode::Gaussian, focal_distance: 9.0, aperture_f_stops: preset.dof_aperture, max_circle_of_confusion_diameter: 24.0, max_depth: 400.0, ..default() });
        }
    }
    if off("NOBLOOM") { e.remove::<Bloom>(); }
    if rt.enabled {
        e.insert((
            CameraMainTextureUsages::default().with(TextureUsages::STORAGE_BINDING),
            SolariLighting::default(),
        ));
    } else {
        if !off("NOSSAO") {
            e.insert(ScreenSpaceAmbientOcclusion {
                quality_level: ScreenSpaceAmbientOcclusionQualityLevel::High,
                ..default()
            });
        }
        if !off("NOTAA") { e.insert((TemporalAntiAliasing::default(), ContrastAdaptiveSharpening { enabled: true, sharpening_strength: 0.45, denoise: false })); }
    }
}

/// Debug toggles: `CHEESE_NOVOL=1` etc. disable individual post effects.
fn off(name: &str) -> bool { std::env::var_os(format!("CHEESE_{name}")).is_some() }

fn fog_for(p: &LookPreset) -> DistanceFog {
    DistanceFog {
        color: p.fog_color,
        directional_light_color: p.sun_color.with_alpha(0.4),
        directional_light_exponent: 30.0,
        falloff: FogFalloff::ExponentialSquared { density: p.fog_density },
    }
}

/// Per-level post-FX grade (kept out of the level preset fns so look tuning and post tuning don't collide).
fn post_tune(l: LevelId, p: &mut LookPreset) {
    match l {
        LevelId::Desert => { p.temperature = -0.02; p.tint = 0.02; p.midtone_gamma = 1.18; p.highlight_gain = 0.94; p.grain = 0.018; p.dof_aperture = 1.5; }
        LevelId::Bunker => { p.temperature = -0.05; p.tint = 0.06; p.shadow_gamma = 1.08; p.grain = 0.01; p.vignette = 0.5; p.chroma = 0.008; p.dof_aperture = 1.5; }
        LevelId::Datacenter => { p.temperature = -0.2; p.tint = -0.02; p.shadow_gamma = 1.05; p.grain = 0.01; p.vignette = 0.45; p.dof_aperture = 1.5; }
        LevelId::Volcano => { p.temperature = 0.03; p.tint = 0.0; p.shadow_gamma = 1.12; p.highlight_gain = 0.95; p.grain = 0.01; p.vignette = 0.45; p.dof_aperture = 1.5; }
        LevelId::City => { p.temperature = -0.13; p.midtone_gamma = 1.08; p.highlight_gain = 0.97; p.grain = 0.02; p.dof_aperture = 1.5; p.motion_blur = false; }
    }
}

fn grading_for(p: &LookPreset) -> ColorGrading {
    use bevy::render::view::{ColorGradingGlobal, ColorGradingSection};
    ColorGrading {
        global: ColorGradingGlobal { post_saturation: p.saturation, temperature: p.temperature, tint: p.tint, ..default() },
        shadows: ColorGradingSection { gamma: p.shadow_gamma, ..default() },
        midtones: ColorGradingSection { contrast: p.contrast, gamma: p.midtone_gamma, ..default() },
        highlights: ColorGradingSection { gain: p.highlight_gain, ..default() },
    }
}

fn select_preset(level: Res<LevelId>, mut preset: ResMut<LookPreset>) {
    *preset = LookPreset::for_level(*level);
    post_tune(*level, &mut preset);
    mats::set_glow_ev(preset.exposure);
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
    mut cams: Query<(&mut DistanceFog, &mut Exposure, &mut ColorGrading), With<Camera3d>>,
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
        l.shadow_maps_enabled = !rt.enabled && std::env::var_os("CHEESE_NOSHADOW").is_none(); // Solari replaces shadow maps
        *t = Transform::from_translation(t.translation).looking_to(preset.sun_dir, Vec3::Y);
        commands.entity(e).insert(bevy::light::CascadeShadowConfigBuilder { num_cascades: 4, minimum_distance: 0.1, maximum_distance: 140.0, first_cascade_far_bound: 6.0, overlap_proportion: 0.2 }.build());
        if !vol && !off("NOVOL") { commands.entity(e).insert(VolumetricLight); }
    }
    ambient.color = preset.ambient;
    ambient.brightness = if rt.enabled { 0.0 } else if preset.sky_hdr.is_some() && std::env::var_os("CHEESE_AMB").is_none() { preset.ambient_brightness } else { std::env::var("CHEESE_AMB").ok().and_then(|v| v.parse().ok()).unwrap_or((preset.illuminance * 0.03).clamp(120.0, 300.0)) };
    clear.0 = preset.fog_color;
    for (mut fog, mut exp, mut grade) in &mut cams {
        *fog = fog_for(&preset);
        *grade = grading_for(&preset);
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

/// Debug: `CHEESE_MAXLIGHTS=N` hides every point/spot light beyond the first N (by entity order) to measure light cost.
fn cap_lights(mut q: Query<(Entity, &mut Visibility), Or<(With<PointLight>, With<SpotLight>)>>, mut done: Local<usize>) {
    let Some(n) = std::env::var("CHEESE_MAXLIGHTS").ok().and_then(|v| v.parse::<usize>().ok()) else { return };
    if q.iter().count() == *done { return; }
    let mut v: Vec<Entity> = q.iter().map(|(e, _)| e).collect();
    v.sort();
    for (i, e) in v.iter().enumerate() { if let Ok((_, mut vis)) = q.get_mut(*e) { let want = if i < n { Visibility::Inherited } else { Visibility::Hidden }; if *vis != want { *vis = want; } } }
    *done = v.len();
}

/// Debug: `CHEESE_MESHDIV=K` keeps only every Kth mesh entity visible (by entity order) to test whether frame cost follows draw count.
fn cap_meshes(mut q: Query<(Entity, &mut Visibility), With<Mesh3d>>, mut done: Local<usize>) {
    let Some(k) = std::env::var("CHEESE_MESHDIV").ok().and_then(|v| v.parse::<usize>().ok()).filter(|k| *k > 1) else { return };
    if q.iter().count() == *done { return; }
    let mut v: Vec<Entity> = q.iter().map(|(e, _)| e).collect();
    v.sort();
    for (i, e) in v.iter().enumerate() { if let Ok((_, mut vis)) = q.get_mut(*e) { let want = if i % k == 0 { Visibility::Inherited } else { Visibility::Hidden }; if *vis != want { *vis = want; } } }
    *done = v.len();
}

/// Unlit meshes (sky dome, sun disc, skyline, muzzle flashes) must not cast shadows: the enclosing
/// sky dome otherwise blocks the sun and leaves the whole level in shadow.
fn unlit_no_shadow(
    mut commands: Commands,
    mats: Res<Assets<StandardMaterial>>,
    q: Query<(Entity, &MeshMaterial3d<StandardMaterial>, &Transform), Without<bevy::light::NotShadowCaster>>,
) {
    let h: f32 = std::env::var("CHEESE_BISECT").ok().and_then(|v| v.parse().ok()).unwrap_or(1e9);
    for (e, m, t) in &q {
        if t.translation.y > h { commands.entity(e).insert(bevy::light::NotShadowCaster); continue; }
        if mats.get(&m.0).is_some_and(|m| m.unlit || !matches!(m.alpha_mode, AlphaMode::Opaque)) {
            commands.entity(e).insert(bevy::light::NotShadowCaster);
        }
    }
}
