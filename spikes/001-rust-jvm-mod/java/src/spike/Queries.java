package spike;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;

/** Spatial and metadata queries over the registry, always fully sorted. */
public final class Queries {

    /** (distanceSq, entity) pair used by the nearest-neighbour query. */
    public static final class NearHit {
        public final double distSq;
        public final Entity entity;

        public NearHit(double distSq, Entity entity) {
            this.distSq = distSq;
            this.entity = entity;
        }
    }

    /**
     * Active entities within radius of the hub, sorted by (distSq, id),
     * truncated to limit.
     */
    public static List<NearHit> nearest(Registry reg, Entity hub, double radiusSq, int limit) {
        ArrayList<NearHit> hits = new ArrayList<>();
        for (Long id : reg.sortedIds()) {
            Entity e = reg.get(id);
            if (e == null || !e.active) {
                continue;
            }
            double dsq = e.pos.distanceSq(hub.pos);
            if (dsq <= radiusSq) {
                hits.add(new NearHit(dsq, e));
            }
        }
        hits.sort(new Comparator<NearHit>() {
            @Override
            public int compare(NearHit a, NearHit b) {
                int c = Double.compare(a.distSq, b.distSq);
                if (c != 0) {
                    return c;
                }
                return Long.compare(a.entity.id, b.entity.id);
            }
        });
        if (hits.size() > limit) {
            return new ArrayList<>(hits.subList(0, limit));
        }
        return hits;
    }

    /** Active entities inside an axis-aligned box, sorted by id, truncated. */
    public static List<Entity> boxQuery(Registry reg, Vec3 min, Vec3 max, int limit) {
        ArrayList<Entity> out = new ArrayList<>();
        for (Long id : reg.sortedIds()) {
            Entity e = reg.get(id);
            if (e == null || !e.active) {
                continue;
            }
            Vec3 p = e.pos;
            if (p.x >= min.x && p.x <= max.x
                    && p.y >= min.y && p.y <= max.y
                    && p.z >= min.z && p.z <= max.z) {
                out.add(e);
                if (out.size() >= limit) {
                    break;
                }
            }
        }
        return out;
    }

    /** Active entities with a tag, sorted by (hp desc, id asc), truncated. */
    public static List<Entity> byTag(Registry reg, String tag, int limit) {
        ArrayList<Entity> out = new ArrayList<>();
        for (Long id : reg.sortedIds()) {
            Entity e = reg.get(id);
            if (e != null && e.active && e.hasTag(tag)) {
                out.add(e);
            }
        }
        out.sort(new Comparator<Entity>() {
            @Override
            public int compare(Entity a, Entity b) {
                int c = Integer.compare(b.hp, a.hp);
                if (c != 0) {
                    return c;
                }
                return Long.compare(a.id, b.id);
            }
        });
        if (out.size() > limit) {
            return new ArrayList<>(out.subList(0, limit));
        }
        return out;
    }

    /** Longest name among active entities (aggregate; order independent). */
    public static String longestName(Registry reg) {
        String best = "";
        int bestLen = -1;
        for (Long id : reg.sortedIds()) {
            Entity e = reg.get(id);
            if (e != null && e.active && e.name.length() > bestLen) {
                bestLen = e.name.length();
                best = e.name;
            }
        }
        return best;
    }
}
