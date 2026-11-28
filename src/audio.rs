use bevy::audio::{AudioPlayer, AudioSource, PlaybackSettings, Volume};
use bevy::prelude::*;
#[allow(unused_imports)] use crate::core::*;

/// Global loudness multiplier applied to every sound this module spawns.
pub const MASTER_VOLUME: f32 = 0.8;
const AMBIENCE_VOLUME: f32 = 0.5;
const MUSIC_VOLUME: f32 = 0.35;
/// Minimum seconds between two Hit sounds / two Geiger ticks.
const HIT_COOLDOWN: f32 = 0.08;
const GEIGER_COOLDOWN: f32 = 0.25;

/// Marker for the looping ambience bed of the current level.
#[derive(Component)] struct AmbienceLoop;
/// Marker for the looping music bed.
#[derive(Component)] struct MusicLoop;

/// Last time (seconds of `Time::elapsed`) a rate-limited sound was started.
#[derive(Default)]
struct SfxLimits { last_hit: Option<f32>, last_geiger: Option<f32> }

pub struct AudioPlugin;
impl Plugin for AudioPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<PlaySfx>()
            .add_systems(OnEnter(AppState::Playing), start_level_audio)
            .add_systems(Update, play_sfx);
    }
}

/// Asset path and per-sound volume (before MASTER_VOLUME) for each effect.
fn sfx_asset(sfx: Sfx) -> (&'static str, f32) {
    match sfx {
        Sfx::Shot => ("audio/shot.wav", 0.8),
        Sfx::Hit => ("audio/hit.wav", 0.7),
        Sfx::RatSqueak => ("audio/rat_squeak.wav", 0.6),
        Sfx::Pickup => ("audio/pickup.wav", 0.7),
        Sfx::Geiger => ("audio/geiger_tick.wav", 0.5),
        Sfx::Hurt => ("audio/hurt.wav", 0.9),
        Sfx::BossRoar => ("audio/boss_roar.wav", 1.0),
        Sfx::Rescue => ("audio/rescue.wav", 0.9),
        Sfx::Win => ("audio/win.wav", 0.9),
    }
}

/// Spawns one-shot players for every PlaySfx message, rate-limiting the chatty ones.
fn play_sfx(
    mut commands: Commands,
    mut events: MessageReader<PlaySfx>,
    asset_server: Res<AssetServer>,
    time: Res<Time>,
    mut limits: Local<SfxLimits>,
) {
    let now = time.elapsed_secs();
    for PlaySfx(sfx) in events.read() {
        let cooldown = match sfx {
            Sfx::Hit => Some((&mut limits.last_hit, HIT_COOLDOWN)),
            Sfx::Geiger => Some((&mut limits.last_geiger, GEIGER_COOLDOWN)),
            _ => None,
        };
        if let Some((last, gap)) = cooldown {
            if last.is_some_and(|t| now - t < gap) {
                continue;
            }
            *last = Some(now);
        }
        let (path, volume) = sfx_asset(*sfx);
        commands.spawn((
            AudioPlayer::<AudioSource>(asset_server.load(path)),
            PlaybackSettings {
                volume: Volume::Linear(MASTER_VOLUME * volume),
                ..PlaybackSettings::DESPAWN
            },
        ));
    }
}

/// Replaces the ambience bed and music loop with the ones for the level being entered.
fn start_level_audio(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    level: Option<Res<LevelId>>,
    old_ambience: Query<Entity, Or<(With<AmbienceLoop>, With<MusicLoop>)>>,
) {
    for e in &old_ambience {
        commands.entity(e).despawn();
    }

    let ambience_path = match level.as_deref().copied().unwrap_or_default() {
        LevelId::Desert => "audio/wind_desert.wav",
        LevelId::Bunker => "audio/bunker_hum.wav",
        LevelId::Datacenter => "audio/datacenter_hum.wav",
        LevelId::City => "audio/city_wind.wav",
        LevelId::Volcano => "audio/volcano_rumble.wav",
    };
    commands.spawn((
        AudioPlayer::<AudioSource>(asset_server.load(ambience_path)),
        PlaybackSettings {
            volume: Volume::Linear(MASTER_VOLUME * AMBIENCE_VOLUME),
            ..PlaybackSettings::LOOP
        },
        AmbienceLoop,
        LevelEntity,
    ));
    commands.spawn((
        AudioPlayer::<AudioSource>(asset_server.load("audio/music.wav")),
        PlaybackSettings {
            volume: Volume::Linear(MASTER_VOLUME * MUSIC_VOLUME),
            ..PlaybackSettings::LOOP
        },
        MusicLoop,
        LevelEntity,
    ));
}
