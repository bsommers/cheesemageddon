use super::*;

#[derive(Component)] struct Hud;
#[derive(Component)] struct TitleCard(f32);
#[derive(Component)] struct HealthFill;
#[derive(Component)] struct RadFill;
#[derive(Component)] struct RadText;
#[derive(Component)] struct GeigerFlash;
#[derive(Component)] struct AmmoText;
#[derive(Component)] struct ScoreText;
#[derive(Component)] struct PromptText;
#[derive(Component)] struct BossRoot;
#[derive(Component)] struct BossFill;

pub fn build(app: &mut App) {
    app.add_systems(OnEnter(AppState::Playing), spawn_hud)
       .add_systems(OnEnter(AppState::Menu), despawn_hud)
       .add_systems(OnEnter(AppState::Won), despawn_hud)
       .add_systems(OnEnter(AppState::Lost), despawn_hud)
       .add_systems(Update, (update_bars, update_texts, geiger, boss_bar, title_card, prompt).run_if(in_state(AppState::Playing)));
}

fn despawn_hud(mut commands: Commands, q: Query<Entity, With<Hud>>) {
    for e in &q { commands.entity(e).despawn(); }
}

fn bar(w: f32, fill: Color, marker: impl Bundle) -> impl Bundle {
    (
        Node { width: px(w), height: px(20), border: UiRect::all(px(3)), ..default() },
        BorderColor::all(YELLOW), BackgroundColor(BLACK),
        children![(Node { width: percent(100), height: percent(100), ..default() }, BackgroundColor(fill), marker)],
    )
}

fn spawn_hud(mut commands: Commands, existing: Query<(), With<Hud>>, level: Res<LevelId>) {
    if !existing.is_empty() { return; } // resuming from pause
    let root = |extra: Node| (Node { position_type: PositionType::Absolute, ..extra }, Hud, GlobalZIndex(10));
    // crosshair
    commands.spawn((root(Node { left: percent(50), top: percent(50), width: px(0), height: px(0), ..default() }), children![
        (Node { position_type: PositionType::Absolute, left: px(-1), top: px(-9), width: px(3), height: px(18), ..default() }, BackgroundColor(YELLOW)),
        (Node { position_type: PositionType::Absolute, left: px(-9), top: px(-1), width: px(18), height: px(3), ..default() }, BackgroundColor(YELLOW)),
    ]));
    // bottom-left: health + radiation
    commands.spawn((root(Node { left: px(24), bottom: px(24), flex_direction: FlexDirection::Column, row_gap: px(8), ..default() }), children![
        text("HEALTH", 16.0, YELLOW), bar(280.0, Color::srgb(0.85, 0.15, 0.1), HealthFill),
        (text("RADIATION 0%", 16.0, Color::srgb(0.4, 1.0, 0.2)), RadText),
        bar(280.0, Color::srgb(0.4, 1.0, 0.2), RadFill),
    ]));
    // bottom-right: ammo
    commands.spawn((root(Node { right: px(24), bottom: px(24), ..default() }), children![(text("0 / 0", 44.0, YELLOW), AmmoText)]));
    // top-left: objective + score
    commands.spawn((root(Node { left: px(24), top: px(24), flex_direction: FlexDirection::Column, row_gap: px(6), ..default() }), children![
        text(objective(*level), 22.0, Color::WHITE),
        (text("Kills 0   Good cheese 0   Radioactive 0", 18.0, YELLOW), ScoreText),
    ]));
    // interaction prompt
    commands.spawn((root(Node { left: percent(50), top: percent(62), margin: UiRect::left(px(-200)), width: px(400), justify_content: JustifyContent::Center, ..default() }), children![(text("", 28.0, YELLOW), PromptText)]));
    // boss bar
    commands.spawn((root(Node { left: percent(25), top: px(96), width: percent(50), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, display: Display::None, ..default() }), BossRoot, children![
        text("PERRING PARKWAY PETE", 20.0, Color::srgb(1.0, 0.3, 0.2)),
        (Node { width: percent(100), height: px(18), border: UiRect::all(px(3)), ..default() }, BorderColor::all(YELLOW), BackgroundColor(BLACK),
            children![(Node { width: percent(100), height: percent(100), ..default() }, BackgroundColor(Color::srgb(0.8, 0.1, 0.1)), BossFill)]),
    ]));
    // geiger flash overlay
    commands.spawn((Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), ..default() },
        BackgroundColor(Color::srgba(0.4, 1.0, 0.1, 0.0)), GeigerFlash, Hud, GlobalZIndex(5)));
    // title card
    commands.spawn((Node { position_type: PositionType::Absolute, width: percent(100), height: percent(100), justify_content: JustifyContent::Center, align_items: AlignItems::Center, flex_direction: FlexDirection::Column, row_gap: px(10), ..default() },
        Hud, GlobalZIndex(20), TitleCard(0.0), children![
            text(level.title(), 64.0, YELLOW),
        ]));
}

fn objective(l: LevelId) -> &'static str {
    match l {
        LevelId::Desert => "Objective: cross the Glowing Wastes and find Jesse the Grey",
        LevelId::Bunker => "Objective: fight through Vault 11-Brie and free Jesse",
        LevelId::Datacenter => "Objective: shut down the rogue Gouda-Mind AI and free Jesse",
        LevelId::City => "Objective: defeat Perring Parkway Pete and free Jesse",
        LevelId::Volcano => "Objective: storm Mount Cheddoom, slay Perring Parkway Pete and free Jesse from Lord Saurind",
    }
}

fn update_bars(hp: Res<HealthHud>, rad: Res<Radiation>, mut h: Query<&mut Node, (With<HealthFill>, Without<RadFill>)>, mut r: Query<&mut Node, (With<RadFill>, Without<HealthFill>)>, mut rt: Query<&mut Text, With<RadText>>) {
    let f = if hp.max > 0.0 { (hp.hp / hp.max).clamp(0.0, 1.0) } else { 0.0 };
    for mut n in &mut h { n.width = percent(f * 100.0); }
    let rv = rad.0.clamp(0.0, 100.0);
    for mut n in &mut r { n.width = percent(rv); }
    for mut t in &mut rt { t.0 = format!("RADIATION {:.0}%", rv); }
}

fn update_texts(ammo: Res<AmmoHud>, score: Res<Score>, mut a: Query<&mut Text, (With<AmmoText>, Without<ScoreText>)>, mut s: Query<&mut Text, (With<ScoreText>, Without<AmmoText>)>) {
    for mut t in &mut a { t.0 = format!("{} / {}", ammo.mag, ammo.reserve); }
    for mut t in &mut s { t.0 = format!("Kills {}   Good cheese {}   Radioactive {}", score.kills, score.good_cheese, score.rad_cheese); }
}

fn geiger(time: Res<Time>, rad: Res<Radiation>, mut q: Query<&mut BackgroundColor, With<GeigerFlash>>) {
    let r = (rad.0 / 100.0).clamp(0.0, 1.0);
    // flicker rate and intensity climb with dose
    let rate = 4.0 + r * 28.0;
    let pulse = ((time.elapsed_secs() * rate).sin() * 0.5 + 0.5).powi(3);
    let alpha = if r < 0.05 { 0.0 } else { pulse * r * 0.25 };
    for mut c in &mut q { c.0 = Color::srgba(0.4, 1.0, 0.1, alpha); }
}

fn boss_bar(bar: Res<BossBar>, mut root: Query<&mut Node, (With<BossRoot>, Without<BossFill>)>, mut fill: Query<&mut Node, (With<BossFill>, Without<BossRoot>)>) {
    for mut n in &mut root { n.display = if bar.0.is_some() { Display::Flex } else { Display::None }; }
    if let Some((hp, max)) = bar.0 {
        for mut n in &mut fill { n.width = percent(if max > 0.0 { (hp / max).clamp(0.0, 1.0) * 100.0 } else { 0.0 }); }
    }
}

fn title_card(mut commands: Commands, time: Res<Time>, mut q: Query<(Entity, &mut TitleCard, &Children)>, mut texts: Query<&mut TextColor>) {
    for (e, mut tc, kids) in &mut q {
        tc.0 += time.delta_secs();
        let t = tc.0;
        let a = if t < 0.5 { t / 0.5 } else if t < 2.5 { 1.0 } else { 1.0 - (t - 2.5) / 1.0 };
        if t >= 3.5 { commands.entity(e).despawn(); continue; }
        for k in kids.iter() {
            if let Ok(mut c) = texts.get_mut(k) { c.0 = c.0.with_alpha(a.clamp(0.0, 1.0)); }
        }
    }
}

fn prompt(p: Res<InteractPrompt>, mut q: Query<&mut Text, With<PromptText>>) {
    let s = p.0.as_deref().unwrap_or("");
    for mut t in &mut q { if t.0 != s { t.0 = s.to_string(); } }
}
