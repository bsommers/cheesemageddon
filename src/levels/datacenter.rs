//! Gouda-Mind Datacenter: AI server-hall level (stub; being built out).
use bevy::prelude::*;
use crate::core::*;

pub struct DatacenterPlugin;
impl Plugin for DatacenterPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(OnEnter(AppState::Playing), build_datacenter.in_set(SpawnSet::Level));
    }
}

fn build_datacenter(mut commands: Commands, level: Res<LevelId>, mut meshes: ResMut<Assets<Mesh>>, mut materials: ResMut<Assets<StandardMaterial>>, mut spec: ResMut<LevelSpec>) {
    if *level != LevelId::Datacenter { return; }
    commands.spawn((Mesh3d(meshes.add(Cuboid::new(80.0, 0.2, 80.0))), MeshMaterial3d(materials.add(Color::srgb(0.1, 0.1, 0.12))), Transform::from_xyz(0.0, -0.1, 0.0), Solid { half: Vec3::new(40.0, 0.1, 40.0) }, LevelEntity));
    spec.half_extent = 40.0;
    spec.player_spawn = Vec3::new(0.0, 1.0, 30.0);
    spec.jesse_pos = Vec3::new(0.0, 0.0, -30.0);
    spec.boss_pos = None;
    spec.enemy_spawns.clear(); spec.cheese_spawns.clear(); spec.radiation_zones.clear();
}
