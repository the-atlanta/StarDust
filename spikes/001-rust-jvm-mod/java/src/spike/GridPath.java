package spike;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.PriorityQueue;

/**
 * A* pathfinding on a deterministic 48x48 grid. Walls depend on the tick so
 * each invocation solves a fresh layout. Tie-breaking is fully ordered
 * (f, x, y) so the result is identical across ports.
 */
public final class GridPath {
    public static final int W = 48;
    public static final int H = 48;

    /** Deterministic wall predicate; borders and endpoints always open. */
    public static boolean isWall(int x, int y, long t) {
        if (x <= 0 || y <= 0 || x >= W - 1 || y >= H - 1) {
            return false;
        }
        return (x * 31 + y * 17 + (int) (t % 7)) % 7 == 0;
    }

    private static int heuristic(int x, int y, int gx, int gy) {
        return Math.abs(x - gx) + Math.abs(y - gy);
    }

    /**
     * A* from (1,1) to (W-2,H-2), 4-directional. Returns path length in
     * steps, or -1 when unreachable. The open list is a priority queue with
     * lexicographic (f, x, y) ordering; closed set is a boolean matrix.
     */
    public static int pathLength(long t) {
        int sx = 1;
        int sy = 1;
        int gx = W - 2;
        int gy = H - 2;
        boolean[][] closed = new boolean[W][H];
        int[][] gScore = new int[W][H];
        for (int x = 0; x < W; x++) {
            for (int y = 0; y < H; y++) {
                gScore[x][y] = Integer.MAX_VALUE;
            }
        }
        PriorityQueue<int[]> open = new PriorityQueue<>(new Comparator<int[]>() {
            @Override
            public int compare(int[] a, int[] b) {
                if (a[0] != b[0]) {
                    return Integer.compare(a[0], b[0]);
                }
                if (a[1] != b[1]) {
                    return Integer.compare(a[1], b[1]);
                }
                return Integer.compare(a[2], b[2]);
            }
        });
        gScore[sx][sy] = 0;
        open.add(new int[]{heuristic(sx, sy, gx, gy), sx, sy});
        int[][] dirs = {{1, 0}, {-1, 0}, {0, 1}, {0, -1}};
        while (!open.isEmpty()) {
            int[] cur = open.poll();
            int cx = cur[1];
            int cy = cur[2];
            if (cx == gx && cy == gy) {
                return gScore[cx][cy];
            }
            if (closed[cx][cy]) {
                continue;
            }
            closed[cx][cy] = true;
            for (int[] d : dirs) {
                int nx = cx + d[0];
                int ny = cy + d[1];
                if (nx < 0 || ny < 0 || nx >= W || ny >= H) {
                    continue;
                }
                if (closed[nx][ny] || isWall(nx, ny, t)) {
                    continue;
                }
                int ng = gScore[cx][cy] + 1;
                if (ng < gScore[nx][ny]) {
                    gScore[nx][ny] = ng;
                    open.add(new int[]{ng + heuristic(nx, ny, gx, gy), nx, ny});
                }
            }
        }
        return -1;
    }

    /** Materialize the path as a list of "x,y" waypoints by walking parents. */
    public static ArrayList<String> pathWaypoints(long t, int maxPoints) {
        ArrayList<String> out = new ArrayList<>();
        // Re-run A* keeping parents this time.
        int sx = 1;
        int sy = 1;
        int gx = W - 2;
        int gy = H - 2;
        boolean[][] closed = new boolean[W][H];
        int[][] gScore = new int[W][H];
        int[][] parent = new int[W][H];
        for (int x = 0; x < W; x++) {
            for (int y = 0; y < H; y++) {
                gScore[x][y] = Integer.MAX_VALUE;
                parent[x][y] = -1;
            }
        }
        PriorityQueue<int[]> open = new PriorityQueue<>(new Comparator<int[]>() {
            @Override
            public int compare(int[] a, int[] b) {
                if (a[0] != b[0]) {
                    return Integer.compare(a[0], b[0]);
                }
                if (a[1] != b[1]) {
                    return Integer.compare(a[1], b[1]);
                }
                return Integer.compare(a[2], b[2]);
            }
        });
        gScore[sx][sy] = 0;
        open.add(new int[]{heuristic(sx, sy, gx, gy), sx, sy});
        int[][] dirs = {{1, 0}, {-1, 0}, {0, 1}, {0, -1}};
        boolean found = false;
        while (!open.isEmpty()) {
            int[] cur = open.poll();
            int cx = cur[1];
            int cy = cur[2];
            if (cx == gx && cy == gy) {
                found = true;
                break;
            }
            if (closed[cx][cy]) {
                continue;
            }
            closed[cx][cy] = true;
            for (int di = 0; di < dirs.length; di++) {
                int nx = cx + dirs[di][0];
                int ny = cy + dirs[di][1];
                if (nx < 0 || ny < 0 || nx >= W || ny >= H) {
                    continue;
                }
                if (closed[nx][ny] || isWall(nx, ny, t)) {
                    continue;
                }
                int ng = gScore[cx][cy] + 1;
                if (ng < gScore[nx][ny]) {
                    gScore[nx][ny] = ng;
                    parent[nx][ny] = cy * W + cx;
                    open.add(new int[]{ng + heuristic(nx, ny, gx, gy), nx, ny});
                }
            }
        }
        if (!found) {
            return out;
        }
        int cx = gx;
        int cy = gy;
        while (!(cx == sx && cy == sy) && out.size() < maxPoints) {
            out.add(0, cx + "," + cy);
            int p = parent[cx][cy];
            if (p < 0) {
                break;
            }
            cx = p % W;
            cy = p / W;
        }
        return out;
    }
}
