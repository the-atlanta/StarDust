// std::thread + std::sync::mpsc: 10 акторов = 10 потоков, спят на recv().
// Эхо-замер: внешний поток-pinger шлёт u64, актор отвечает, меряем RTT.
#[path = "../common.rs"]
mod common;
use common::*;
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant};

fn main() {
    // 9 idle-акторов
    let mut keep = Vec::new();
    for _ in 0..9 {
        let (tx, rx) = channel::<u8>();
        thread::spawn(move || while rx.recv().is_ok() {});
        keep.push(tx);
    }
    // эхо-актор
    let (ping_tx, ping_rx) = channel::<u64>();
    let (pong_tx, pong_rx) = channel::<u64>();
    thread::spawn(move || {
        while let Ok(v) = ping_rx.recv() {
            pong_tx.send(v).unwrap();
        }
    });
    thread::sleep(Duration::from_millis(100));
    print_stats("std-threads");

    // warm-up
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
    report("rtt_ns", &mut rtt);
    std::mem::forget(keep); // держим акторов живыми до конца idle-фазы
    idle_phase();
}
