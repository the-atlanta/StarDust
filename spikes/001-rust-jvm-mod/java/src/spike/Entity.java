package spike;

import java.util.ArrayList;

/** One registry entity: a mob-like record with physics state and metadata. */
public final class Entity {
    public final long id;
    public String name;
    public Vec3 pos;
    public Vec3 vel;
    public int hp;
    public boolean active;
    public ArrayList<String> tags;
    public long spawnTick;
    public int kills;

    public Entity(long id, String name, Vec3 pos, Vec3 vel, int hp, ArrayList<String> tags, long spawnTick) {
        this.id = id;
        this.name = name;
        this.pos = pos;
        this.vel = vel;
        this.hp = hp;
        this.active = true;
        this.tags = tags;
        this.spawnTick = spawnTick;
        this.kills = 0;
    }

    public boolean hasTag(String tag) {
        for (int i = 0; i < tags.size(); i++) {
            if (tags.get(i).equals(tag)) {
                return true;
            }
        }
        return false;
    }

    /** Fixed-point scaled coordinate, used in strings/checksums. */
    public long scaledX() {
        return Math.round(pos.x * 1_000_000.0);
    }

    public long scaledY() {
        return Math.round(pos.y * 1_000_000.0);
    }

    public long scaledZ() {
        return Math.round(pos.z * 1_000_000.0);
    }

    public String shortDesc() {
        StringBuilder sb = new StringBuilder(64);
        sb.append('#').append(id).append(' ').append(name);
        sb.append(" hp=").append(hp);
        sb.append(active ? " A" : " D");
        return sb.toString();
    }
}
