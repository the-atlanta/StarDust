package spike;

import java.util.ArrayList;
import java.util.List;

/**
 * Hand-rolled JSON: value model, serializer and recursive-descent parser.
 * No external libraries. Numbers are kept as raw literal strings so a
 * parse/serialize round-trip is byte-identical on both ports.
 *
 * Supported grammar: objects, arrays, strings (with escapes), numbers,
 * booleans, null. Only ASCII is ever produced by the writer.
 */
public final class Json {

    // ---------------------------------------------------------------- model

    public abstract static class Value {
        public abstract void writeTo(StringBuilder sb);

        public String serialize() {
            StringBuilder sb = new StringBuilder(256);
            writeTo(sb);
            return sb.toString();
        }

        public Obj asObj() {
            return (Obj) this;
        }

        public Arr asArr() {
            return (Arr) this;
        }

        public Str asStr() {
            return (Str) this;
        }

        public Num asNum() {
            return (Num) this;
        }
    }

    public static final class Obj extends Value {
        public final ArrayList<String> keys = new ArrayList<>();
        public final ArrayList<Value> vals = new ArrayList<>();

        public Obj put(String k, Value v) {
            keys.add(k);
            vals.add(v);
            return this;
        }

        public Value get(String k) {
            for (int i = 0; i < keys.size(); i++) {
                if (keys.get(i).equals(k)) {
                    return vals.get(i);
                }
            }
            return null;
        }

        public int size() {
            return keys.size();
        }

        @Override
        public void writeTo(StringBuilder sb) {
            sb.append('{');
            for (int i = 0; i < keys.size(); i++) {
                if (i > 0) {
                    sb.append(',');
                }
                writeEscaped(sb, keys.get(i));
                sb.append(':');
                vals.get(i).writeTo(sb);
            }
            sb.append('}');
        }
    }

    public static final class Arr extends Value {
        public final ArrayList<Value> items = new ArrayList<>();

        public Arr add(Value v) {
            items.add(v);
            return this;
        }

        public int size() {
            return items.size();
        }

        public Value at(int i) {
            return items.get(i);
        }

        @Override
        public void writeTo(StringBuilder sb) {
            sb.append('[');
            for (int i = 0; i < items.size(); i++) {
                if (i > 0) {
                    sb.append(',');
                }
                items.get(i).writeTo(sb);
            }
            sb.append(']');
        }
    }

    public static final class Str extends Value {
        public final String s;

        public Str(String s) {
            this.s = s;
        }

        @Override
        public void writeTo(StringBuilder sb) {
            writeEscaped(sb, s);
        }
    }

    /** Number preserved as a raw literal (integer or fixed-point text). */
    public static final class Num extends Value {
        public final String raw;

        public Num(String raw) {
            this.raw = raw;
        }

        public static Num ofLong(long v) {
            return new Num(Long.toString(v));
        }

        /** Fixed-point with exactly 6 decimals from a scaled long. */
        public static Num ofScaled(long scaled) {
            return new Num(formatScaled(scaled));
        }

        public long toLong() {
            // Integer part only; literals we emit never use exponents.
            String r = raw;
            int dot = r.indexOf('.');
            String ip = dot < 0 ? r : r.substring(0, dot);
            if (ip.isEmpty() || ip.equals("-")) {
                return 0;
            }
            return Long.parseLong(ip);
        }

        @Override
        public void writeTo(StringBuilder sb) {
            sb.append(raw);
        }
    }

    public static final class Bool extends Value {
        public final boolean b;

        public Bool(boolean b) {
            this.b = b;
        }

        @Override
        public void writeTo(StringBuilder sb) {
            sb.append(b ? "true" : "false");
        }
    }

    public static final class Null extends Value {
        public static final Null INSTANCE = new Null();

        @Override
        public void writeTo(StringBuilder sb) {
            sb.append("null");
        }
    }

    // -------------------------------------------------------- formatting

    /** Format a value scaled by 1e6 with exactly 6 fractional digits. */
    public static String formatScaled(long scaled) {
        boolean neg = scaled < 0;
        long a = neg ? -scaled : scaled;
        long ip = a / 1_000_000L;
        long fp = a % 1_000_000L;
        String frac = Long.toString(fp);
        StringBuilder sb = new StringBuilder(24);
        if (neg) {
            sb.append('-');
        }
        sb.append(ip).append('.');
        for (int i = frac.length(); i < 6; i++) {
            sb.append('0');
        }
        sb.append(frac);
        return sb.toString();
    }

    /** Escape a string into the builder, including surrounding quotes. */
    public static void writeEscaped(StringBuilder sb, String s) {
        sb.append('"');
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            switch (c) {
                case '"':
                    sb.append("\\\"");
                    break;
                case '\\':
                    sb.append("\\\\");
                    break;
                case '\n':
                    sb.append("\\n");
                    break;
                case '\t':
                    sb.append("\\t");
                    break;
                case '\r':
                    sb.append("\\r");
                    break;
                default:
                    if (c < 0x20) {
                        sb.append("\\u00");
                        char hi = "0123456789abcdef".charAt((c >> 4) & 0xf);
                        char lo = "0123456789abcdef".charAt(c & 0xf);
                        sb.append(hi).append(lo);
                    } else {
                        sb.append(c);
                    }
            }
        }
        sb.append('"');
    }

    // ----------------------------------------------------------- parser

    public static final class ParseException extends RuntimeException {
        public ParseException(String msg) {
            super(msg);
        }
    }

    private static final class Cursor {
        final String s;
        int i;

        Cursor(String s) {
            this.s = s;
            this.i = 0;
        }

        void skipWs() {
            while (i < s.length()) {
                char c = s.charAt(i);
                if (c == ' ' || c == '\t' || c == '\n' || c == '\r') {
                    i++;
                } else {
                    break;
                }
            }
        }

        char peek() {
            if (i >= s.length()) {
                throw new ParseException("unexpected end at " + i);
            }
            return s.charAt(i);
        }

        char next() {
            char c = peek();
            i++;
            return c;
        }

        void expect(char c) {
            char got = next();
            if (got != c) {
                throw new ParseException("expected '" + c + "' got '" + got + "' at " + (i - 1));
            }
        }
    }

    public static Value parse(String text) {
        Cursor c = new Cursor(text);
        c.skipWs();
        Value v = parseValue(c);
        c.skipWs();
        if (c.i != text.length()) {
            throw new ParseException("trailing data at " + c.i);
        }
        return v;
    }

    private static Value parseValue(Cursor c) {
        c.skipWs();
        char ch = c.peek();
        switch (ch) {
            case '{':
                return parseObj(c);
            case '[':
                return parseArr(c);
            case '"':
                return new Str(parseString(c));
            case 't':
                expectLiteral(c, "true");
                return new Bool(true);
            case 'f':
                expectLiteral(c, "false");
                return new Bool(false);
            case 'n':
                expectLiteral(c, "null");
                return Null.INSTANCE;
            default:
                return parseNumber(c);
        }
    }

    private static void expectLiteral(Cursor c, String lit) {
        for (int k = 0; k < lit.length(); k++) {
            c.expect(lit.charAt(k));
        }
    }

    private static Obj parseObj(Cursor c) {
        Obj obj = new Obj();
        c.expect('{');
        c.skipWs();
        if (c.peek() == '}') {
            c.next();
            return obj;
        }
        while (true) {
            c.skipWs();
            String key = parseString(c);
            c.skipWs();
            c.expect(':');
            Value v = parseValue(c);
            obj.put(key, v);
            c.skipWs();
            char sep = c.next();
            if (sep == '}') {
                break;
            }
            if (sep != ',') {
                throw new ParseException("expected ',' or '}' at " + (c.i - 1));
            }
        }
        return obj;
    }

    private static Arr parseArr(Cursor c) {
        Arr arr = new Arr();
        c.expect('[');
        c.skipWs();
        if (c.peek() == ']') {
            c.next();
            return arr;
        }
        while (true) {
            Value v = parseValue(c);
            arr.add(v);
            c.skipWs();
            char sep = c.next();
            if (sep == ']') {
                break;
            }
            if (sep != ',') {
                throw new ParseException("expected ',' or ']' at " + (c.i - 1));
            }
        }
        return arr;
    }

    private static String parseString(Cursor c) {
        c.expect('"');
        StringBuilder sb = new StringBuilder(32);
        while (true) {
            char ch = c.next();
            if (ch == '"') {
                break;
            }
            if (ch == '\\') {
                char esc = c.next();
                switch (esc) {
                    case '"':
                        sb.append('"');
                        break;
                    case '\\':
                        sb.append('\\');
                        break;
                    case '/':
                        sb.append('/');
                        break;
                    case 'b':
                        sb.append('\b');
                        break;
                    case 'f':
                        sb.append('\f');
                        break;
                    case 'n':
                        sb.append('\n');
                        break;
                    case 'r':
                        sb.append('\r');
                        break;
                    case 't':
                        sb.append('\t');
                        break;
                    case 'u': {
                        int code = 0;
                        for (int k = 0; k < 4; k++) {
                            char hd = c.next();
                            code = code * 16 + hexVal(hd);
                        }
                        sb.append((char) code);
                        break;
                    }
                    default:
                        throw new ParseException("bad escape \\" + esc);
                }
            } else {
                sb.append(ch);
            }
        }
        return sb.toString();
    }

    private static int hexVal(char c) {
        if (c >= '0' && c <= '9') {
            return c - '0';
        }
        if (c >= 'a' && c <= 'f') {
            return c - 'a' + 10;
        }
        if (c >= 'A' && c <= 'F') {
            return c - 'A' + 10;
        }
        throw new ParseException("bad hex digit " + c);
    }

    private static Num parseNumber(Cursor c) {
        int start = c.i;
        if (c.peek() == '-') {
            c.next();
        }
        while (c.i < c.s.length()) {
            char ch = c.s.charAt(c.i);
            if ((ch >= '0' && ch <= '9') || ch == '.' || ch == 'e' || ch == 'E'
                    || ch == '+' || ch == '-') {
                c.i++;
            } else {
                break;
            }
        }
        if (c.i == start) {
            throw new ParseException("bad number at " + start);
        }
        return new Num(c.s.substring(start, c.i));
    }

    // --------------------------------------------------- workload helpers

    /** Serialize an entity to a JSON object (fixed-point coordinates). */
    public static Obj entityToJson(Entity e) {
        Obj o = new Obj();
        o.put("id", Num.ofLong(e.id));
        o.put("name", new Str(e.name));
        o.put("hp", Num.ofLong(e.hp));
        o.put("act", new Bool(e.active));
        Arr pos = new Arr();
        pos.add(Num.ofScaled(e.scaledX()));
        pos.add(Num.ofScaled(e.scaledY()));
        pos.add(Num.ofScaled(e.scaledZ()));
        o.put("pos", pos);
        Arr vel = new Arr();
        vel.add(Num.ofScaled(Math.round(e.vel.x * 1_000_000.0)));
        vel.add(Num.ofScaled(Math.round(e.vel.y * 1_000_000.0)));
        vel.add(Num.ofScaled(Math.round(e.vel.z * 1_000_000.0)));
        o.put("vel", vel);
        Arr tags = new Arr();
        for (String t : e.tags) {
            tags.add(new Str(t));
        }
        o.put("tags", tags);
        return o;
    }

    /** Serialize the nearest-neighbour result set for a tick. */
    public static String nearToJson(long tick, long hubId, List<Queries.NearHit> near) {
        Obj o = new Obj();
        o.put("tick", Num.ofLong(tick));
        o.put("hub", Num.ofLong(hubId));
        o.put("count", Num.ofLong(near.size()));
        Arr arr = new Arr();
        for (Queries.NearHit h : near) {
            Obj he = new Obj();
            he.put("id", Num.ofLong(h.entity.id));
            he.put("name", new Str(h.entity.name));
            he.put("hp", Num.ofLong(h.entity.hp));
            he.put("dsq", Num.ofScaled(Math.round(h.distSq * 1_000_000.0)));
            arr.add(he);
        }
        o.put("near", arr);
        return o.serialize();
    }

    /** Serialize the entire registry (sorted by id) for snapshotting. */
    public static String registryToJson(Registry reg) {
        Obj o = new Obj();
        o.put("version", Num.ofLong(1));
        o.put("count", Num.ofLong(reg.size()));
        Arr arr = new Arr();
        for (Long id : reg.sortedIds()) {
            Entity e = reg.get(id);
            if (e != null) {
                arr.add(entityToJson(e));
            }
        }
        o.put("entities", arr);
        return o.serialize();
    }

    /** Count entity objects inside a parsed snapshot document. */
    public static int countEntitiesInSnapshot(Value v) {
        Obj o = v.asObj();
        Value ents = o.get("entities");
        if (ents == null) {
            return 0;
        }
        return ents.asArr().size();
    }
}
