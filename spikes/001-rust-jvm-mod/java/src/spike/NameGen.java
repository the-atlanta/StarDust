package spike;

/**
 * Deterministic procedural mob-name generator. Consumes the shared RNG in a
 * fixed order (a, b, c, serial) so the Rust port generates identical names.
 */
public final class NameGen {
    private static final String[] SYLLABLES = {
        "ka", "zu", "ri", "mo", "ta", "el", "in", "or",
        "va", "sh", "lu", "ne", "xa", "pi", "go", "ur"
    };

    public static final String[] TAGS = {
        "undead", "beast", "spirit", "golem", "slime", "drake", "imp", "wisp",
        "orc", "elf", "dwarf", "pixie", "troll", "shade", "elemental", "construct"
    };

    public static String generate(Rng rng) {
        int a = (int) rng.nextBelow(16);
        int b = (int) rng.nextBelow(16);
        int c = (int) rng.nextBelow(16);
        long serial = 100 + rng.nextBelow(900);
        StringBuilder sb = new StringBuilder(16);
        String first = SYLLABLES[a];
        sb.append(Character.toUpperCase(first.charAt(0)));
        sb.append(first.charAt(1));
        sb.append(SYLLABLES[b]);
        if (c % 2 == 0) {
            sb.append(SYLLABLES[c]);
        }
        sb.append('-');
        sb.append(serial);
        return sb.toString();
    }

    /** Pick k (0..3) tags; duplicates allowed by design. */
    public static java.util.ArrayList<String> pickTags(Rng rng) {
        int k = (int) rng.nextBelow(4);
        java.util.ArrayList<String> out = new java.util.ArrayList<>(k);
        for (int i = 0; i < k; i++) {
            out.add(TAGS[(int) rng.nextBelow(16)]);
        }
        return out;
    }
}
