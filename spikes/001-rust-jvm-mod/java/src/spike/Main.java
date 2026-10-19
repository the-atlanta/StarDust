package spike;

import java.util.List;

/**
 * Entry point. Deterministic tick loop over an entity registry, emulating a
 * Minecraft-mod-style workload: HashMap churn, spatial queries, chat/log
 * string assembly, manual JSON ser/de, vector math, file IO, RLE, A*.
 *
 * Usage: java -jar spike-java.jar [ticks] [workdir]
 * Prints START first (for startup-time measurement), then runs the loop and
 * prints the final checksum lines.
 */
public final class Main {

    public static void main(String[] args) {
        long ticks = 200;
        String workDir = ".";
        if (args.length >= 1) {
            ticks = Long.parseLong(args[0]);
        }
        if (args.length >= 2) {
            workDir = args[1];
        }

        System.out.println("START ticks=" + ticks);
        System.out.flush();

        Checksum ck = new Checksum();
        Rng rng = new Rng(0x9E3779B97F4A7C15L);
        Registry reg = new Registry();
        Events events = new Events();

        String motd = ChatLog.motd(ticks, 4096);
        ck.feedString(motd);

        reg.spawnInitial(rng, 4096);

        long bytesWritten = 0;
        long jsonRoundTrips = 0;

        for (long t = 0; t < ticks; t++) {
            // 1. spawns
            if (t % 10 == 0) {
                for (int i = 0; i < 8; i++) {
                    reg.spawn(rng, t);
                }
            }

            // 2. physics, 3. aura, 4. despawns
            reg.physicsTick(t);
            reg.healAura(t);
            List<Long> removed = reg.despawn(t);

            // 5. spatial query around the hub entity
            Entity hub = reg.hub();
            List<Queries.NearHit> near =
                    Queries.nearest(reg, hub, 128.0 * 128.0, 16);

            // 6. tick log line
            String firstName = near.isEmpty() ? "-" : near.get(0).entity.name;
            long firstDsq = near.isEmpty() ? -1L : (long) near.get(0).distSq;
            String logLine = ChatLog.tickLog(t, hub, near.size(), firstName, firstDsq);
            ck.feedString(logLine);

            // 7. chat segment + wrapped variant
            String chat = ChatLog.chatSegment(near);
            ck.feedString(chat);
            String wrapped = ChatLog.wordWrap(chat, 48);
            ck.feedString(wrapped);

            // 8. events
            events.scheduleTick(t, reg.size());
            String evLine = events.drainSummary();
            ck.feedString(evLine);

            // 9. loot roll for the nearest entity
            String loot = Loot.lootLine(t, near.isEmpty() ? null : near.get(0));
            ck.feedString(loot);

            // 10. JSON ser/de round trip of the query result
            String nearJson = Json.nearToJson(t, hub == null ? -1 : hub.id, near);
            ck.feedString(nearJson);
            Json.Value parsed = Json.parse(nearJson);
            String re = parsed.serialize();
            if (!re.equals(nearJson)) {
                System.out.println("JSON-ROUNDTRIP-FAIL tick=" + t);
                System.exit(1);
            }
            jsonRoundTrips++;

            // 11. secondary queries
            String box = ChatLog.boxLine(Queries.boxQuery(
                    reg,
                    new Vec3(-100, -100, -100),
                    new Vec3(100, 100, 100),
                    8));
            ck.feedString(box);
            String tag = NameGen.TAGS[(int) (t % 16)];
            String tagLine = ChatLog.tagLine(tag, Queries.byTag(reg, tag, 8));
            ck.feedString(tagLine);

            // 12. hub heading (normalized velocity), scaled to longs
            if (hub != null) {
                Vec3 dir = hub.vel.normalized();
                ck.feedLong(Math.round(dir.x * 1_000_000.0));
                ck.feedLong(Math.round(dir.y * 1_000_000.0));
                ck.feedLong(Math.round(dir.z * 1_000_000.0));
            }

            // 13. every 25 ticks: pathfinding + full snapshot
            if (t % 25 == 0) {
                int pathLen = GridPath.pathLength(t);
                ck.feedLong(pathLen);
                List<String> wps = GridPath.pathWaypoints(t, 8);
                StringBuilder wpLine = new StringBuilder(64);
                wpLine.append("WP:").append(wps.size()).append(':');
                for (String w : wps) {
                    wpLine.append(w).append(';');
                }
                ck.feedString(wpLine.toString());

                Snapshot.SnapshotStat st = Snapshot.writeAndVerify(reg, workDir, t);
                ck.feedLong(st.bytesWritten);
                ck.feedLong(st.bytesRead);
                ck.feedLong(st.rleLength);
                ck.feedLong(st.rleOk ? 1 : 0);
                ck.feedLong(st.parsedEntities);
                bytesWritten += st.bytesWritten;
            }

            // 14. despawn record + population count
            ck.feedLong(removed.size());
            ck.feedLong(reg.size());
            ck.feedLong(reg.totalHp());
            ck.feedString(Queries.longestName(reg));
        }

        System.out.println("checksum=" + ck.hex());
        System.out.println("entities=" + reg.size());
        System.out.println("bytes_written=" + bytesWritten);
        System.out.println("json_roundtrips=" + jsonRoundTrips);
        System.out.println("checksum_bytes=" + ck.totalBytes());
        System.out.flush();
    }
}
