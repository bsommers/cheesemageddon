//! `--bench [--bench-frames N]`: vsync off; after a warm-up in `Playing`, records N real frame times, prints
//! avg/min/max FPS and p50/p95/p99 frame ms as one `BENCH ...` line, then exits. Use with `tools/bench.sh`.
use bevy::prelude::*;

use crate::core::*;

const WARMUP: u32 = 240;

#[derive(Resource, Default)]
struct Bench { frame: u32, ms: Vec<f32> }

pub struct BenchPlugin;
impl Plugin for BenchPlugin {
    fn build(&self, app: &mut App) {
        if std::env::args().any(|a| a == "--bench") {
            app.init_resource::<Bench>().add_systems(Update, record.run_if(in_state(AppState::Playing)));
        }
    }
}

fn record(time: Res<Time<Real>>, mut b: ResMut<Bench>, mut exit: MessageWriter<AppExit>, meshes: Query<&ViewVisibility, With<Mesh3d>>, all: Query<Entity>, lights: Query<(), Or<(With<PointLight>, With<SpotLight>)>>) {
    let want: usize = std::env::args().skip_while(|a| a != "--bench-frames").nth(1).and_then(|s| s.parse().ok()).unwrap_or(600);
    b.frame += 1;
    if b.frame <= WARMUP { return; }
    b.ms.push(time.delta_secs() * 1000.0);
    if b.ms.len() < want { return; }
    let mut v = b.ms.clone();
    v.sort_by(|a, c| a.total_cmp(c));
    let avg = v.iter().sum::<f32>() / v.len() as f32;
    let pct = |p: f32| v[((v.len() as f32 * p) as usize).min(v.len() - 1)];
    let vis = meshes.iter().filter(|v| v.get()).count();
    println!("BENCH meshes={} visible={} entities={} lights={} frames={} avg_fps={:.1} avg_ms={:.2} p50={:.2} p95={:.2} p99={:.2} max={:.2}", meshes.iter().count(), vis, all.iter().count(), lights.iter().count(), v.len(), 1000.0 / avg, avg, pct(0.5), pct(0.95), pct(0.99), v[v.len() - 1]);
    exit.write(AppExit::Success);
}
