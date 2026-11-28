use bevy::ui_widgets::{observe, Activate};
use super::*;

#[derive(Component)] struct Colby;

pub fn build(app: &mut App) {
    app.add_systems(Update, (boot_timer.run_if(in_state(AppState::Boot)),
            menu_keys.run_if(in_state(AppState::Menu)),
            spin_colby.run_if(in_state(AppState::Menu)),
            pause_toggle,
            won_keys.run_if(in_state(AppState::Won)),
            lost_keys.run_if(in_state(AppState::Lost)),
            ensure_camera.run_if(not(in_state(AppState::Playing))).run_if(not(in_state(AppState::Boot))),
        ))
       .add_systems(OnEnter(AppState::Menu), (spawn_menu, free_cursor))
       .add_systems(OnEnter(AppState::Paused), (spawn_pause, free_cursor))
       .add_systems(OnEnter(AppState::Won), (spawn_won, free_cursor))
       .add_systems(OnEnter(AppState::Lost), (spawn_lost, free_cursor))
       .add_systems(OnExit(AppState::Menu), cleanup)
       .add_systems(OnExit(AppState::Paused), cleanup)
       .add_systems(OnExit(AppState::Won), cleanup)
       .add_systems(OnExit(AppState::Lost), cleanup);
}

fn boot_timer(time: Res<Time>, mut t: Local<f32>, mut next: ResMut<NextState<AppState>>) {
    *t += time.delta_secs();
    if *t >= 1.0 { next.set(AppState::Menu); }
}

fn free_cursor(mut cursor: Query<&mut bevy::window::CursorOptions>) {
    for mut c in &mut cursor {
        c.visible = true;
        c.grab_mode = bevy::window::CursorGrabMode::None;
    }
}

fn cleanup(mut commands: Commands, q: Query<Entity, Or<(With<ScreenUi>, With<UiCam>, With<Colby>)>>) {
    for e in &q { commands.entity(e).despawn(); }
}

/// Guarantee some camera exists so UI renders even if gameplay cameras are gone.
fn ensure_camera(mut commands: Commands, cams: Query<(), With<Camera>>) {
    if cams.is_empty() { commands.spawn((Camera2d, UiCam)); }
}

fn start_level(commands: &mut Commands, next: &mut NextState<AppState>, level: LevelId) {
    commands.insert_resource(level);
    commands.insert_resource(Score::default());
    commands.insert_resource(Radiation::default());
    next.set(AppState::Playing);
}

fn spawn_menu(mut commands: Commands, assets: Res<AssetServer>) {
    // 3D portrait: dedicated camera + model + light, all removed on exit.
    commands.spawn((Camera3d::default(), Transform::from_xyz(0.0, 1.0, 4.0).looking_at(Vec3::new(0.0, 0.8, 0.0), Vec3::Y), UiCam));
    commands.spawn((DirectionalLight { illuminance: 12000.0, ..default() }, Transform::from_xyz(2.0, 4.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y), UiCam));
    commands.spawn((WorldAssetRoot(assets.load("models/super_colby.glb#Scene0")), Transform::from_xyz(2.2, 0.0, 0.0), Colby));

    commands.spawn((screen_root(Color::NONE), children![
        text("CHEESEMAGEDDON", 84.0, YELLOW),
        text("Save Jesse the Grey", 32.0, Color::WHITE),
        (hazard_button("START"), observe(|_: On<Activate>, mut c: Commands, mut n: ResMut<NextState<AppState>>, l: Res<LevelId>| start_level(&mut c, &mut n, *l))),
        (hazard_button("QUIT"), observe(|_: On<Activate>, mut e: MessageWriter<AppExit>| { e.write(AppExit::Success); })),
        text("Level select: [1] Glowing Wastes  [2] Vault 11-Brie  [3] Gouda-Mind Datacenter", 20.0, Color::srgb(0.8, 0.8, 0.8)),
        text("[4] Downtown Cheddar City  [5] Mouldor: Mount Cheddoom", 20.0, Color::srgb(0.8, 0.8, 0.8)),
        text("Enter: Start    Q: Quit", 18.0, Color::srgb(0.6, 0.6, 0.6)),
    ]));
}

fn spin_colby(time: Res<Time>, mut q: Query<&mut Transform, With<Colby>>) {
    for mut t in &mut q { t.rotate_y(0.8 * time.delta_secs()); }
}

fn menu_keys(k: Res<ButtonInput<KeyCode>>, mut commands: Commands, mut next: ResMut<NextState<AppState>>, level: Res<LevelId>, mut exit: MessageWriter<AppExit>) {
    let pick = if k.just_pressed(KeyCode::Digit1) { Some(LevelId::Desert) }
        else if k.just_pressed(KeyCode::Digit2) { Some(LevelId::Bunker) }
        else if k.just_pressed(KeyCode::Digit3) { Some(LevelId::Datacenter) }
        else if k.just_pressed(KeyCode::Digit4) { Some(LevelId::City) }
        else if k.just_pressed(KeyCode::Digit5) { Some(LevelId::Volcano) }
        else if k.just_pressed(KeyCode::Enter) { Some(*level) } else { None };
    if let Some(l) = pick { start_level(&mut commands, &mut next, l); }
    if k.just_pressed(KeyCode::KeyQ) { exit.write(AppExit::Success); }
}

fn pause_toggle(k: Res<ButtonInput<KeyCode>>, state: Res<State<AppState>>, mut next: ResMut<NextState<AppState>>) {
    if !k.just_pressed(KeyCode::Escape) { return; }
    match state.get() {
        AppState::Playing => next.set(AppState::Paused),
        AppState::Paused => next.set(AppState::Playing),
        _ => {}
    }
}

fn spawn_pause(mut commands: Commands) {
    commands.spawn((screen_root(PANEL), children![
        text("PAUSED", 72.0, YELLOW),
        text("Esc: resume", 24.0, Color::WHITE),
    ]));
}

fn spawn_won(mut commands: Commands) {
    commands.spawn((screen_root(PANEL), children![
        text("Jesse is safe!", 80.0, YELLOW),
        text("Super Colby saves the day.", 28.0, Color::WHITE),
        text("Enter: back to menu", 22.0, Color::srgb(0.8, 0.8, 0.8)),
    ]));
}

fn spawn_lost(mut commands: Commands) {
    commands.spawn((screen_root(Color::srgba(0.25, 0.0, 0.0, 0.85)), children![
        text("COLBY IS DOWN", 80.0, Color::srgb(1.0, 0.2, 0.1)),
        (hazard_button("RETRY (R)"), observe(|_: On<Activate>, mut c: Commands, mut n: ResMut<NextState<AppState>>, l: Res<LevelId>| start_level(&mut c, &mut n, *l))),
        text("Esc: menu", 22.0, Color::srgb(0.8, 0.8, 0.8)),
    ]));
}

fn won_keys(k: Res<ButtonInput<KeyCode>>, mut next: ResMut<NextState<AppState>>) {
    if k.just_pressed(KeyCode::Enter) || k.just_pressed(KeyCode::Space) { next.set(AppState::Menu); }
}

fn lost_keys(k: Res<ButtonInput<KeyCode>>, mut commands: Commands, mut next: ResMut<NextState<AppState>>, level: Res<LevelId>) {
    if k.just_pressed(KeyCode::KeyR) { start_level(&mut commands, &mut next, *level); }
    else if k.just_pressed(KeyCode::Escape) { next.set(AppState::Menu); }
}
