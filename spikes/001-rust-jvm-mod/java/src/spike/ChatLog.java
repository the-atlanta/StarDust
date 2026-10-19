package spike;

import java.util.ArrayList;
import java.util.List;

/**
 * Chat/log string assembly: heavy StringBuilder use, joins, padding and a
 * greedy word-wrap pass. All inputs are deterministic so the exact bytes
 * produced match the Rust port.
 */
public final class ChatLog {

    /** One-line tick summary for the rolling log. */
    public static String tickLog(long t, Entity hub, int nearCount, String firstName, long firstDsq) {
        StringBuilder sb = new StringBuilder(96);
        sb.append('T').append(t);
        sb.append("|hub=").append(hub == null ? "-" : hub.name);
        sb.append("|near=").append(nearCount);
        sb.append("|first=").append(firstName);
        sb.append("|d0=").append(firstDsq);
        return sb.toString();
    }

    /** Chat lines "said" by the top neighbours, joined into one segment. */
    public static String chatSegment(List<Queries.NearHit> top) {
        StringBuilder sb = new StringBuilder(128);
        int n = Math.min(3, top.size());
        for (int i = 0; i < n; i++) {
            if (i > 0) {
                sb.append(" ; ");
            }
            Entity e = top.get(i).entity;
            sb.append('<').append(e.name).append('>');
            sb.append(" hp=").append(e.hp);
            sb.append(" p=").append((long) e.pos.x)
                    .append(',').append((long) e.pos.y)
                    .append(',').append((long) e.pos.z);
            sb.append(" tags=").append(joinTags(e.tags));
        }
        if (n == 0) {
            sb.append("<silence>");
        }
        return sb.toString();
    }

    public static String joinTags(List<String> tags) {
        if (tags.isEmpty()) {
            return "[]";
        }
        StringBuilder sb = new StringBuilder(32);
        sb.append('[');
        for (int i = 0; i < tags.size(); i++) {
            if (i > 0) {
                sb.append(',');
            }
            sb.append(tags.get(i));
        }
        sb.append(']');
        return sb.toString();
    }

    /**
     * Greedy word wrap at the given column. Splits on single spaces; words
     * longer than width are hard-split. Deterministic and allocation-heavy,
     * which is the point of the exercise.
     */
    public static String wordWrap(String text, int width) {
        StringBuilder out = new StringBuilder(text.length() + 32);
        int col = 0;
        int i = 0;
        int n = text.length();
        while (i < n) {
            int sp = text.indexOf(' ', i);
            String word = (sp < 0) ? text.substring(i) : text.substring(i, sp);
            int wlen = word.length();
            while (wlen > width) {
                if (col > 0) {
                    out.append('\n');
                    col = 0;
                }
                out.append(word, 0, width);
                word = word.substring(width);
                wlen -= width;
            }
            if (col == 0) {
                out.append(word);
                col = wlen;
            } else if (col + 1 + wlen <= width) {
                out.append(' ').append(word);
                col += 1 + wlen;
            } else {
                out.append('\n').append(word);
                col = wlen;
            }
            if (sp < 0) {
                break;
            }
            i = sp + 1;
        }
        return out.toString();
    }

    /** Left-pad a string to width with spaces (no-op when already longer). */
    public static String padLeft(String s, int width) {
        if (s.length() >= width) {
            return s;
        }
        StringBuilder sb = new StringBuilder(width);
        for (int i = s.length(); i < width; i++) {
            sb.append(' ');
        }
        sb.append(s);
        return sb.toString();
    }

    /** Server-style MOTD banner assembled once at startup. */
    public static String motd(long ticks, int initialEntities) {
        StringBuilder sb = new StringBuilder(256);
        sb.append("+--------------------------------------+\n");
        sb.append("|  STARDUST SPIKE 001 :: tick engine   |\n");
        sb.append("+--------------------------------------+\n");
        sb.append("ticks=").append(ticks).append('\n');
        sb.append("initial_entities=").append(initialEntities).append('\n');
        sb.append("mode=").append("deterministic").append('\n');
        return sb.toString();
    }

    /** Compact "BOX" line summarising a box query. */
    public static String boxLine(List<Entity> box) {
        StringBuilder sb = new StringBuilder(64);
        sb.append("BOX:").append(box.size()).append(':');
        for (Entity e : box) {
            sb.append(e.id).append(',');
        }
        return sb.toString();
    }

    /** Compact "TAG" line summarising a tag query. */
    public static String tagLine(String tag, List<Entity> hits) {
        StringBuilder sb = new StringBuilder(64);
        sb.append("TAG:").append(tag).append(':').append(hits.size()).append(':');
        for (Entity e : hits) {
            sb.append(e.id).append('/');
            sb.append(e.hp).append(',');
        }
        return sb.toString();
    }
}
