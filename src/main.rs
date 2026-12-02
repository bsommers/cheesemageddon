mod core; mod render; mod entities; mod levels; mod ui; mod audio; mod flow;
use bevy::prelude::*;
use bevy::render::{settings::{RenderCreation, WgpuSettings}, RenderPlugin as BevyRenderPlugin};
use bevy::solari::SolariPlugins;
fn main() {
    let mut app = App::new();
    let rt = std::env::args().any(|a| a == "--rt") && !std::env::args().any(|a| a == "--no-rt");
    let mut wgpu = WgpuSettings::default();
    if rt { wgpu.features |= SolariPlugins::required_wgpu_features(); }
    let res: Option<(u32, u32)> = std::env::args().skip_while(|a| a != "--res").nth(1).and_then(|v| { let (w, h) = v.split_once('x')?; Some((w.parse().ok()?, h.parse().ok()?)) });
    let mut resolution = bevy::window::WindowResolution::default();
    if let Some((w, h)) = res { resolution = bevy::window::WindowResolution::new(w, h).with_scale_factor_override(1.0); }
    app.add_plugins(DefaultPlugins.set(BevyRenderPlugin { render_creation: RenderCreation::Automatic(Box::new(wgpu)), ..default() }).set(AssetPlugin { file_path: asset_root(), ..default() }).set(WindowPlugin { primary_window: Some(Window { title: "Cheesemageddon".into(), resolution, present_mode: if std::env::args().any(|a| a == "--bench") { bevy::window::PresentMode::AutoNoVsync } else { bevy::window::PresentMode::AutoVsync }, ..default() }), ..default() }));
    app.add_plugins((flow::FlowPlugin, render::RenderPlugin, audio::AudioPlugin, ui::UiPlugin,
        levels::desert::DesertPlugin, levels::bunker::BunkerPlugin, levels::datacenter::DatacenterPlugin, levels::city::CityPlugin, levels::volcano::VolcanoPlugin,
        entities::player::PlayerPlugin, entities::enemies::EnemiesPlugin, entities::boss::BossPlugin,
        entities::jesse::JessePlugin, entities::cheese::CheesePlugin, entities::fatniss::FatnissPlugin));
    app.run();
}

/// Assets live next to Cargo.toml; the binary may be run from anywhere (cargo target dir is elsewhere).
fn asset_root() -> String {
    if std::path::Path::new("assets").is_dir() { "assets".into() } else { concat!(env!("CARGO_MANIFEST_DIR"), "/assets").into() }
}
