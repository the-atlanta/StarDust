// mio + hand-rolled loop: один поток, Poll + Waker. 10 «акторов» = 10 регистраций
// (9 idle-waker'ов + 1 эхо-токен). Эхо: внешний поток кладёт t0 в AtomicU64 и
// зовёт waker.wake(); луп меряет wake-latency (t1-t0) и отвечает через std mpsc.
#[path = "../common.rs"]
mod common;
use common::*;
use mio::{Events, Poll, Token, Waker};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const ECHO: Token = Token(0);
const TOTAL: u64 = 11_000;
const SKIP: u64 = 1_000;

fn main() {
    let mut poll = Poll::new().unwrap();
    let waker = Arc::new(Waker::new(poll.registry(), ECHO).unwrap());
    // 9 idle-«акторов»: регистрации, которые никогда не будятся.
    let _idle: Vec<Waker> = (1..10)
        .map(|i| Waker::new(poll.registry(), Token(i)).unwrap())
        .collect();
    let mut events = Events::with_capacity(128);

    let base = Instant::now();
    let t0shared = Arc::new(AtomicU64::new(0));
    let (pong_tx, pong_rx) = std::sync::mpsc::channel::<u64>();
    let (done_tx, done_rx) = std::sync::mpsc::channel::<Vec<u64>>();

    std::thread::sleep(Duration::from_millis(50));
    print_stats("mio-loop");

    {
        let waker = waker.clone();
        let t0shared = t0shared.clone();
        std::thread::spawn(move || {
            let mut rtt = Vec::with_capacity((TOTAL - SKIP) as usize);
            for i in 0..TOTAL {
                let t0 = Instant::now();
                t0shared.store((t0 - base).as_nanos() as u64, Ordering::SeqCst);
                waker.wake().unwrap();
                pong_rx.recv().unwrap();
                if i >= SKIP {
                    rtt.push(t0.elapsed().as_nanos() as u64);
                }
            }
            done_tx.send(rtt).unwrap();
        });
    }

    let mut wake_lat = Vec::with_capacity((TOTAL - SKIP) as usize);
    let mut handled = 0u64;
    while handled < TOTAL {
        poll.poll(&mut events, None).unwrap();
        for ev in events.iter() {
            if ev.token() == ECHO {
                let t1 = (Instant::now() - base).as_nanos() as u64;
                let t0 = t0shared.load(Ordering::SeqCst);
                if handled >= SKIP {
                    wake_lat.push(t1.saturating_sub(t0));
                }
                pong_tx.send(handled).unwrap();
                handled += 1;
            }
        }
    }
    report("wake_lat_ns", &mut wake_lat);
    let mut rtt = done_rx.recv().unwrap();
    report("rtt_ns", &mut rtt);

    if let Ok(s) = std::env::var("IDLE_SECS") {
        let secs: u64 = s.parse().unwrap();
        println!("IDLE_START");
        use std::io::Write;
        std::io::stdout().flush().unwrap();
        poll.poll(&mut events, Some(Duration::from_secs(secs))).unwrap();
        println!("IDLE_END");
    }
}
