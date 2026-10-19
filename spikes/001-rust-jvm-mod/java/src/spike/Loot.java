package spike;

/**
 * Weighted loot tables with deterministic rolls derived from (tick, entityId)
 * through Rng.mix64 — no shared RNG state consumed, so rolls stay identical
 * across ports regardless of call scheduling.
 */
public final class Loot {

    public static final class LootEntry {
        public final String name;
        public final int weight;
        public final int minQty;
        public final int maxQty;

        public LootEntry(String name, int weight, int minQty, int maxQty) {
            this.name = name;
            this.weight = weight;
            this.minQty = minQty;
            this.maxQty = maxQty;
        }
    }

    public static final LootEntry[] TABLE = {
        new LootEntry("bone", 30, 1, 3),
        new LootEntry("rotten_flesh", 25, 1, 4),
        new LootEntry("slime_ball", 12, 1, 2),
        new LootEntry("ender_pearl", 4, 1, 1),
        new LootEntry("gunpowder", 10, 1, 2),
        new LootEntry("string", 8, 1, 3),
        new LootEntry("iron_nugget", 6, 1, 2),
        new LootEntry("star_shard", 3, 1, 1),
        new LootEntry("ancient_scale", 2, 1, 1),
    };

    private static int totalWeight() {
        int w = 0;
        for (LootEntry e : TABLE) {
            w += e.weight;
        }
        return w;
    }

    /** Deterministic weighted pick for (tick, entityId). */
    public static LootEntry roll(long tick, long entityId) {
        long h = Rng.mix64(tick * 0x9E3779B97F4A7C15L ^ entityId);
        long slot = (h >>> 1) % totalWeight();
        int acc = 0;
        for (LootEntry e : TABLE) {
            acc += e.weight;
            if (slot < acc) {
                return e;
            }
        }
        return TABLE[0];
    }

    /** Deterministic quantity for (tick, entityId). */
    public static int quantity(LootEntry entry, long tick, long entityId) {
        long h = Rng.mix64(entityId * 0x2545F4914F6CDD1DL ^ tick);
        long span = entry.maxQty - entry.minQty + 1L;
        return entry.minQty + (int) ((h >>> 1) % span);
    }

    /** "LOOT:name xN" line for the nearest entity of the tick, if any. */
    public static String lootLine(long tick, Queries.NearHit hit) {
        if (hit == null) {
            return "LOOT:none";
        }
        long id = hit.entity.id;
        LootEntry entry = roll(tick, id);
        int qty = quantity(entry, tick, id);
        return "LOOT:" + entry.name + " x" + qty;
    }
}
