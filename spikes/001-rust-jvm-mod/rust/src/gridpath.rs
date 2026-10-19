//! A* pathfinding on a deterministic 48x48 grid. Walls depend on the tick so
//! each invocation solves a fresh layout. Tie-breaking is fully ordered
//! (f, x, y) so the result is identical across ports.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

pub const W: usize = 48;
pub const H: usize = 48;

/// Deterministic wall predicate; borders and endpoints always open.
pub fn is_wall(x: usize, y: usize, t: u64) -> bool {
    if x <= 0 || y <= 0 || x >= W - 1 || y >= H - 1 {
        return false;
    }
    (x * 31 + y * 17 + (t % 7) as usize) % 7 == 0
}

fn heuristic(x: usize, y: usize, gx: usize, gy: usize) -> i64 {
    (x as i64 - gx as i64).abs() + (y as i64 - gy as i64).abs()
}

/// A* from (1,1) to (W-2,H-2), 4-directional. Returns path length in steps,
/// or -1 when unreachable. Open list pops in lexicographic (f, x, y) order,
/// matching the Java PriorityQueue comparator exactly.
pub fn path_length(t: u64) -> i64 {
    let (sx, sy) = (1usize, 1usize);
    let (gx, gy) = (W - 2, H - 2);
    let mut closed = [[false; H]; W];
    let mut g_score = [[i64::MAX; H]; W];
    let mut open: BinaryHeap<Reverse<(i64, i64, i64)>> = BinaryHeap::new();
    g_score[sx][sy] = 0;
    open.push(Reverse((heuristic(sx, sy, gx, gy), sx as i64, sy as i64)));
    let dirs: [(i64, i64); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    while let Some(Reverse((_f, cx, cy))) = open.pop() {
        let (cx, cy) = (cx as usize, cy as usize);
        if cx == gx && cy == gy {
            return g_score[cx][cy];
        }
        if closed[cx][cy] {
            continue;
        }
        closed[cx][cy] = true;
        for (dx, dy) in dirs {
            let nx = cx as i64 + dx;
            let ny = cy as i64 + dy;
            if nx < 0 || ny < 0 || nx >= W as i64 || ny >= H as i64 {
                continue;
            }
            let (nx, ny) = (nx as usize, ny as usize);
            if closed[nx][ny] || is_wall(nx, ny, t) {
                continue;
            }
            let ng = g_score[cx][cy] + 1;
            if ng < g_score[nx][ny] {
                g_score[nx][ny] = ng;
                open.push(Reverse((ng + heuristic(nx, ny, gx, gy), nx as i64, ny as i64)));
            }
        }
    }
    -1
}

/// Materialize the path as a list of "x,y" waypoints by walking parents.
pub fn path_waypoints(t: u64, max_points: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let (sx, sy) = (1usize, 1usize);
    let (gx, gy) = (W - 2, H - 2);
    let mut closed = [[false; H]; W];
    let mut g_score = [[i64::MAX; H]; W];
    let mut parent = [[-1i64; H]; W];
    let mut open: BinaryHeap<Reverse<(i64, i64, i64)>> = BinaryHeap::new();
    g_score[sx][sy] = 0;
    open.push(Reverse((heuristic(sx, sy, gx, gy), sx as i64, sy as i64)));
    let dirs: [(i64, i64); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];
    let mut found = false;
    while let Some(Reverse((_f, cx, cy))) = open.pop() {
        let (cx, cy) = (cx as usize, cy as usize);
        if cx == gx && cy == gy {
            found = true;
            break;
        }
        if closed[cx][cy] {
            continue;
        }
        closed[cx][cy] = true;
        for (dx, dy) in dirs {
            let nx = cx as i64 + dx;
            let ny = cy as i64 + dy;
            if nx < 0 || ny < 0 || nx >= W as i64 || ny >= H as i64 {
                continue;
            }
            let (nx, ny) = (nx as usize, ny as usize);
            if closed[nx][ny] || is_wall(nx, ny, t) {
                continue;
            }
            let ng = g_score[cx][cy] + 1;
            if ng < g_score[nx][ny] {
                g_score[nx][ny] = ng;
                parent[nx][ny] = (cy * W + cx) as i64;
                open.push(Reverse((ng + heuristic(nx, ny, gx, gy), nx as i64, ny as i64)));
            }
        }
    }
    if !found {
        return out;
    }
    let mut cx = gx;
    let mut cy = gy;
    while !(cx == sx && cy == sy) && out.len() < max_points {
        out.insert(0, format!("{},{}", cx, cy));
        let p = parent[cx][cy];
        if p < 0 {
            break;
        }
        cx = (p % W as i64) as usize;
        cy = (p / W as i64) as usize;
    }
    out
}
