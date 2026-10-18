// smol: Executor на главном потоке, 10 задач-акторов.
// Эхо: внешний std-поток будит актор через smol::channel (send_blocking).
#[path = "../common.rs"]
mod common;
use common::*;
use std::time::{Duration, Instant};

fn main() {
    let ex = &smol::Executor::new();
    smol::block_on(ex.run(async move {
        let mut keep = Vec::new();
        for _ in 0..9 {
            let (tx, rx) = smol::channel::unbounded::<u8>();
            ex.spawn(async move { while rx.recv().await.is_ok() {} }).detach();
            keep.push(tx);
        }
        let (ping_tx, ping_rx) = smol::channel::unbounded::<u64>();
        let (pong_tx, pong_rx) = std::sync::mpsc::channel::<u64>();
        ex.spawn(async move {
            while let Ok(v) = ping_rx.recv().await {
                pong_tx.send(v).unwrap();
            }
        })
        .detach();
        smol::Timer::after(Duration::from_millis(100)).await;
        print_stats("smol");

        let (done_tx, done_rx) = smol::channel::unbounded::<Vec<u64>>();
        std::thread::spawn(move || {
            for i in 0..1_000u64 {
                ping_tx.send_blocking(i).unwrap();
                pong_rx.recv().unwrap();
            }
            let n = 10_000u64;
            let mut rtt = Vec::with_capacity(n as usize);
            for i in 0..n {
                let t0 = Instant::now();
                ping_tx.send_blocking(i).unwrap();
                pong_rx.recv().unwrap();
                rtt.push(t0.elapsed().as_nanos() as u64);
            }
            done_tx.send_blocking(rtt).unwrap();
        });
        let mut rtt = done_rx.recv().await.unwrap();
        report("rtt_ns", &mut rtt);
        std::mem::forget(keep); // держим акторов живыми до конца idle-фазы

        if let Ok(s) = std::env::var("IDLE_SECS") {
            let secs: u64 = s.parse().unwrap();
            println!("IDLE_START");
            use std::io::Write;
            std::io::stdout().flush().unwrap();
            smol::Timer::after(Duration::from_secs(secs)).await;
            println!("IDLE_END");
        }
    }));
}
