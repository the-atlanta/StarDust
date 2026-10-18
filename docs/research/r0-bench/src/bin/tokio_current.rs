// tokio current_thread: весь рантайм на главном потоке, 10 задач-акторов.
// Эхо: внешний std-поток будит актор через tokio mpsc, ответ — через std mpsc.
#[path = "../common.rs"]
mod common;
use common::*;
use std::time::{Duration, Instant};
use tokio::runtime::Builder;
use tokio::sync::mpsc as tmpsc;

fn main() {
    let rt = Builder::new_current_thread().enable_time().build().unwrap();
    rt.block_on(async move {
        let mut keep = Vec::new();
        for _ in 0..9 {
            let (tx, mut rx) = tmpsc::unbounded_channel::<u8>();
            tokio::spawn(async move { while rx.recv().await.is_some() {} });
            keep.push(tx);
        }
        let (ping_tx, mut ping_rx) = tmpsc::unbounded_channel::<u64>();
        let (pong_tx, pong_rx) = std::sync::mpsc::channel::<u64>();
        tokio::spawn(async move {
            while let Some(v) = ping_rx.recv().await {
                pong_tx.send(v).unwrap();
            }
        });
        tokio::task::yield_now().await;
        std::thread::sleep(Duration::from_millis(100));
        print_stats("tokio-current");

        let (done_tx, mut done_rx) = tmpsc::unbounded_channel::<Vec<u64>>();
        std::thread::spawn(move || {
            for i in 0..1_000u64 {
                ping_tx.send(i).unwrap();
                pong_rx.recv().unwrap();
            }
            let n = 10_000u64;
            let mut rtt = Vec::with_capacity(n as usize);
            for i in 0..n {
                let t0 = Instant::now();
                ping_tx.send(i).unwrap();
                pong_rx.recv().unwrap();
                rtt.push(t0.elapsed().as_nanos() as u64);
            }
            done_tx.send(rtt).unwrap();
        });
        let mut rtt = done_rx.recv().await.unwrap();
        report("rtt_ns", &mut rtt);
        std::mem::forget(keep); // держим акторов живыми до конца idle-фазы

        if let Ok(s) = std::env::var("IDLE_SECS") {
            let secs: u64 = s.parse().unwrap();
            println!("IDLE_START");
            use std::io::Write;
            std::io::stdout().flush().unwrap();
            tokio::time::sleep(Duration::from_secs(secs)).await;
            println!("IDLE_END");
        }
    });
}
