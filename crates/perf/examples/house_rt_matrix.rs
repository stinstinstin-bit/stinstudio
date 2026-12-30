//! Paced native engine diagnostic: real callback duration and deadline count, no GUI or audio device.
//! Usage: house_rt_matrix <synthetic-project> <threads> <seconds> [block]. Run each count in a fresh process.
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};
use wave_engine::{Engine, NoPlugins, Project};
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    assert!((3..=4).contains(&args.len()), "usage: house_rt_matrix <scratch project> <threads> <seconds> [block]");
    let threads: usize = args[1].parse().unwrap();
    let seconds: f64 = args[2].parse().unwrap();
    assert!((1..=8).contains(&threads) && (5.0..=90.0).contains(&seconds));
    let e = Engine::new(Project::routed(), Arc::new(NoPlugins));
    e.open(Path::new(&args[0])).expect("open scratch");
    assert_eq!(e.project().tracks.len(), 24);
    assert_eq!(e.project().song_end(), 640.0);
    assert!(e.state().missing.is_empty(), "fixture has missing sources");
    e.set_render_workers(threads);
    let sr = 44_100.0;
    let block = args.get(3).map_or(512, |b| b.parse::<usize>().expect("block"));
    assert!(matches!(block, 256 | 512 | 1024 | 2048));
    let mut rt = e.create_rt(sr, block);
    let pool = rt.workers();
    wave_engine::pool::boost_priority_for(block as u32, sr as u32);
    e.play(64.0);
    let (mut l, mut r) = (vec![0.0; block], vec![0.0; block]);
    let interval = Duration::from_secs_f64(block as f64 / sr as f64);
    for _ in 0..32 {
        rt.process(&mut l, &mut r, None);
    }
    let base = e.shared().underruns();
    let mut peak = 0.0f32;
    let mut loads = Vec::with_capacity((seconds * sr as f64 / block as f64).ceil() as usize + 1);
    let t0 = Instant::now();
    let mut next = t0;
    let mut last = 0u64;
    while t0.elapsed().as_secs_f64() < seconds {
        let t = Instant::now();
        rt.process(&mut l, &mut r, None);
        let load = t.elapsed().as_secs_f64() / interval.as_secs_f64();
        loads.push(load);
        for x in l.iter().chain(&r) {
            assert!(x.is_finite());
            peak = peak.max(x.abs());
        }
        let s = t0.elapsed().as_secs();
        if s / 10 > last / 10 {
            eprintln!("threads={threads} t={s}s shared_underruns={}", e.shared().underruns() - base);
            last = s;
        }
        next += interval;
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else {
            next = now;
        }
    }
    assert!(peak > 1e-5, "fixture silent");
    let late = loads.iter().filter(|&&x| x > 1.0).count();
    loads.sort_by(f64::total_cmp);
    let mean = loads.iter().sum::<f64>() / loads.len() as f64;
    let p99 = loads[(loads.len() * 99 / 100).min(loads.len() - 1)];
    let p999 = loads[(loads.len() * 999 / 1000).min(loads.len() - 1)];
    println!(
        "{{\"threads\":{threads},\"workers\":{pool},\"block\":{block},\"seconds\":{:.3},\"blocks\":{},\"meanLoad\":{mean:.4},\"p99Load\":{p99:.4},\"p999Load\":{p999:.4},\"maxLoad\":{:.4},\"lateBlocks\":{late},\"sharedUnderruns\":{},\"peak\":{peak:.5}}}",
        t0.elapsed().as_secs_f64(),
        loads.len(),
        loads.last().unwrap(),
        e.shared().underruns() - base
    );
}
