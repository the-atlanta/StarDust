package spike;

import java.util.ArrayList;
import java.util.Comparator;

/**
 * Tiny priority event bus. Events accumulate during a tick and are drained
 * in (priority asc, seq asc) order, producing one summary string.
 */
public final class Events {

    public static final class Event {
        public final int priority;
        public final long seq;
        public final String kind;
        public final String payload;

        public Event(int priority, long seq, String kind, String payload) {
            this.priority = priority;
            this.seq = seq;
            this.kind = kind;
            this.payload = payload;
        }
    }

    private final ArrayList<Event> pending = new ArrayList<>();
    private long seq = 0;

    public void push(int priority, String kind, String payload) {
        pending.add(new Event(priority, seq++, kind, payload));
    }

    public int pendingCount() {
        return pending.size();
    }

    /**
     * Schedule the deterministic per-tick events:
     * scan every 3 ticks, regen every 5, alert every 11.
     */
    public void scheduleTick(long t, int entityCount) {
        if (t % 3 == 0) {
            push(2, "scan", "n=" + entityCount);
        }
        if (t % 5 == 0) {
            push(1, "regen", "t=" + t);
        }
        if (t % 11 == 0) {
            push(0, "alert", "t=" + t);
        }
    }

    /** Drain everything, ordered; returns "EV:kind,kind,..." summary. */
    public String drainSummary() {
        pending.sort(new Comparator<Event>() {
            @Override
            public int compare(Event a, Event b) {
                int c = Integer.compare(a.priority, b.priority);
                if (c != 0) {
                    return c;
                }
                return Long.compare(a.seq, b.seq);
            }
        });
        StringBuilder sb = new StringBuilder(8 + pending.size() * 8);
        sb.append("EV:");
        for (int i = 0; i < pending.size(); i++) {
            if (i > 0) {
                sb.append(',');
            }
            sb.append(pending.get(i).kind);
        }
        pending.clear();
        return sb.toString();
    }
}
