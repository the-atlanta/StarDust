package spike;

import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.Iterator;
import java.util.List;
import java.util.Map;

/**
 * Entity registry: the HashMap heart of the workload. All iteration that
 * affects results goes through sortedIds() so behavior is deterministic
 * regardless of hash order (and identical to the Rust port).
 */
public final class Registry {
    public static final double DT = 0.05;
    public static final double DAMP = 0.99;
    public static final double BOUND = 512.0;

    private final HashMap<Long, Entity> map = new HashMap<>();
    private long nextId = 0;

    public int size() {
        return map.size();
    }

    public Entity get(long id) {
        return map.get(id);
    }

    /** Deterministically create and insert one entity. */
    public Entity spawn(Rng rng, long tick) {
        long id = nextId++;
        String name = NameGen.generate(rng);
        Vec3 pos = new Vec3(
                rng.nextRange(-256.0, 256.0),
                rng.nextRange(-256.0, 256.0),
                rng.nextRange(-256.0, 256.0));
        Vec3 vel = new Vec3(
                rng.nextRange(-4.0, 4.0),
                rng.nextRange(-4.0, 4.0),
                rng.nextRange(-4.0, 4.0));
        int hp = 60 + (int) rng.nextBelow(40);
        ArrayList<String> tags = NameGen.pickTags(rng);
        Entity e = new Entity(id, name, pos, vel, hp, tags, tick);
        map.put(id, e);
        return e;
    }

    public void spawnInitial(Rng rng, int count) {
        for (int i = 0; i < count; i++) {
            spawn(rng, 0);
        }
    }

    /** All ids, ascending. The only iteration order the workload relies on. */
    public List<Long> sortedIds() {
        ArrayList<Long> ids = new ArrayList<>(map.keySet());
        Collections.sort(ids);
        return ids;
    }

    /** Entity with the smallest id, or null when empty. */
    public Entity hub() {
        long best = Long.MAX_VALUE;
        Entity out = null;
        for (Map.Entry<Long, Entity> en : map.entrySet()) {
            if (en.getKey() < best) {
                best = en.getKey();
                out = en.getValue();
            }
        }
        return out;
    }

    /**
     * Physics integration pass in sorted-id order:
     * damping, Euler integration, axis bounce, periodic decay.
     */
    public void physicsTick(long t) {
        List<Long> ids = sortedIds();
        double[] posArr = new double[3];
        double[] velArr = new double[3];
        for (Long id : ids) {
            Entity e = map.get(id);
            if (e == null) {
                continue;
            }
            e.vel.scaleAssign(DAMP);
            e.pos.addScaledAssign(e.vel, DT);

            posArr[0] = e.pos.x;
            posArr[1] = e.pos.y;
            posArr[2] = e.pos.z;
            velArr[0] = e.vel.x;
            velArr[1] = e.vel.y;
            velArr[2] = e.vel.z;
            for (int axis = 0; axis < 3; axis++) {
                Vec3.bounceAxis(posArr, velArr, axis, BOUND);
            }
            e.pos.x = posArr[0];
            e.pos.y = posArr[1];
            e.pos.z = posArr[2];
            e.vel.x = velArr[0];
            e.vel.y = velArr[1];
            e.vel.z = velArr[2];

            if ((t + (e.id % 97)) % 13 == 0) {
                e.hp -= 1;
                if (e.hp <= 0) {
                    e.hp = 0;
                    e.active = false;
                }
            }
        }
    }

    /** Heal aura: every 20 ticks all living entities recover a little. */
    public void healAura(long t) {
        if (t % 20 != 0) {
            return;
        }
        List<Long> ids = sortedIds();
        for (Long id : ids) {
            Entity e = map.get(id);
            if (e != null && e.hp > 0 && e.hp < 100) {
                e.hp = Math.min(100, e.hp + 2);
                if (e.hp > 0) {
                    e.active = true;
                }
            }
        }
    }

    /** Remove inactive entities every 7th tick; returns removed ids sorted. */
    public List<Long> despawn(long t) {
        ArrayList<Long> removed = new ArrayList<>();
        if (t % 7 != 0) {
            return removed;
        }
        List<Long> ids = sortedIds();
        for (Long id : ids) {
            Entity e = map.get(id);
            if (e != null && !e.active) {
                removed.add(id);
            }
        }
        for (Long id : removed) {
            map.remove(id);
        }
        return removed;
    }

    /** Total hitpoints across the registry (aggregate stat). */
    public long totalHp() {
        long sum = 0;
        for (Entity e : map.values()) {
            sum += e.hp;
        }
        return sum;
    }

    /** Count entities carrying a given tag. */
    public int countTag(String tag) {
        int n = 0;
        for (Entity e : map.values()) {
            if (e.hasTag(tag)) {
                n++;
            }
        }
        return n;
    }

    /** Remove every entity (used between scenario phases if needed). */
    public void clear() {
        map.clear();
    }

    /** Raw entry iterator for read-only aggregation that sorts downstream. */
    public Iterator<Map.Entry<Long, Entity>> entries() {
        return map.entrySet().iterator();
    }
}
