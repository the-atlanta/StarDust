package spike;

/** Rolling FNV-1a 64-bit checksum over byte streams and little-endian longs. */
public final class Checksum {
    private static final long OFFSET = 0xcbf29ce484222325L;
    private static final long PRIME = 0x100000001b3L;

    private long h = OFFSET;
    private long totalBytes = 0;

    public void feedByte(byte b) {
        h ^= (b & 0xffL);
        h *= PRIME;
        totalBytes++;
    }

    public void feedBytes(byte[] data, int off, int len) {
        for (int i = off; i < off + len; i++) {
            h ^= (data[i] & 0xffL);
            h *= PRIME;
        }
        totalBytes += len;
    }

    public void feedBytes(byte[] data) {
        feedBytes(data, 0, data.length);
    }

    public void feedString(String s) {
        // All workload strings are pure ASCII; encode manually to keep it
        // byte-identical with the Rust side without a Charset lookup.
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            feedByte((byte) (c & 0x7f));
        }
    }

    /** Feed a long as 8 little-endian bytes. */
    public void feedLong(long v) {
        for (int i = 0; i < 8; i++) {
            feedByte((byte) ((v >>> (i * 8)) & 0xff));
        }
    }

    public long value() {
        return h;
    }

    public long totalBytes() {
        return totalBytes;
    }

    public String hex() {
        String digits = Long.toHexString(h);
        StringBuilder sb = new StringBuilder(16);
        for (int i = digits.length(); i < 16; i++) {
            sb.append('0');
        }
        sb.append(digits);
        return sb.toString();
    }
}
