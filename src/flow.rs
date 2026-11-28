//! Integrator: state/level lifecycle. Pause (Playing<->Paused) must not rebuild the level; see `FreshStart`.
use bevy::prelude::*;
use crate::core::*;
pub struct FlowPlugin;
impl Plugin for FlowPlugin { fn build(&self, app: &mut App) {
    app.init_state::<AppState>().init_resource::<LevelId>().init_resource::<LevelSpec>().init_resource::<Radiation>()
       .init_resource::<Score>().init_resource::<BossBar>().init_resource::<AmmoHud>().init_resource::<HealthHud>()
       .add_message::<LevelComplete>().add_message::<JesseRescued>();
    configure_sets(app);
    // `--level desert|bunker|datacenter|city|volcano`: skip the menu (used by QA screenshots).
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--level") {
        let lv = match args.get(i + 1).map(String::as_str) { Some("bunker") => LevelId::Bunker, Some("datacenter") => LevelId::Datacenter, Some("city") => LevelId::City, Some("volcano") => LevelId::Volcano, _ => LevelId::Desert };
        app.insert_resource(lv).insert_resource(SkipMenu);
        app.add_systems(Update, skip_menu.run_if(|s: Res<State<AppState>>| matches!(**s, AppState::Boot | AppState::Menu)));
    }
    app.add_systems(OnEnter(AppState::Menu), teardown)
       .add_systems(OnEnter(AppState::Won), teardown)
       .add_systems(OnEnter(AppState::Lost), teardown)
       .add_systems(OnEnter(AppState::Playing), end_fresh.in_set(SpawnSet::Post))
       .add_systems(Update, advance_level.run_if(in_state(AppState::Playing)));
} }

fn teardown(mut commands: Commands, q: Query<Entity, Or<(With<LevelEntity>, With<Player>, With<Enemy>, With<Boss>, With<Jesse>, With<CheeseKind>)>>,
    mut fresh: ResMut<FreshStart>, mut rad: ResMut<Radiation>, mut score: ResMut<Score>, mut boss: ResMut<BossBar>, mut spec: ResMut<LevelSpec>) {
    for e in &q { commands.entity(e).try_despawn(); }
    *fresh = FreshStart(true); rad.0 = 0.0; *boss = BossBar(None); *spec = LevelSpec::default();
    if matches!(*score, Score { .. }) { /* keep score for Won screen until next run */ }
}
fn end_fresh(mut fresh: ResMut<FreshStart>) { fresh.0 = false; }

fn advance_level(mut done: MessageReader<LevelComplete>, mut level: ResMut<LevelId>, mut next: ResMut<NextState<AppState>>,
    mut commands: Commands, q: Query<Entity, Or<(With<LevelEntity>, With<Player>, With<Enemy>, With<Boss>, With<Jesse>, With<CheeseKind>)>>,
    mut fresh: ResMut<FreshStart>, mut rad: ResMut<Radiation>, mut boss: ResMut<BossBar>, mut spec: ResMut<LevelSpec>) {
    if done.read().next().is_none() { return; }
    done.clear();
    match level.next() {
        Some(n) => {
            for e in &q { commands.entity(e).try_despawn(); }
            *level = n; *fresh = FreshStart(true); rad.0 = 0.0; *boss = BossBar(None); *spec = LevelSpec::default();
            next.set(AppState::Playing); // identity transition re-runs OnEnter(Playing)
        }
        None => next.set(AppState::Won),
    }
}

#[derive(Resource)] struct SkipMenu;
fn skip_menu(mut next: ResMut<NextState<AppState>>, mut done: Local<bool>) { if !*done { *done = true; next.set(AppState::Playing); } }
