package spike;

import java.util.ArrayList;

/**
 * Byte run-length codec used on snapshot data. Format: pairs of
 * (count:1..255, value). Round-trip is verified by the caller.
 */
public final class Rle {

    public static byte[] encode(byte[] in) {
        ArrayList<Byte> out = new ArrayList<>(in.length / 2 + 16);
        int i = 0;
        while (i < in.length) {
            byte v = in[i];
            int run = 1;
            while (i + run < in.length && in[i + run] == v && run < 255) {
                run++;
            }
            out.add((byte) run);
            out.add(v);
            i += run;
        }
        byte[] res = new byte[out.size()];
        for (int k = 0; k < res.length; k++) {
            res[k] = out.get(k);
        }
        return res;
    }

    public static byte[] decode(byte[] enc) {
        ArrayList<Byte> out = new ArrayList<>(enc.length * 2);
        for (int i = 0; i + 1 < enc.length; i += 2) {
            int count = enc[i] & 0xff;
            byte v = enc[i + 1];
            for (int k = 0; k < count; k++) {
                out.add(v);
            }
        }
        byte[] res = new byte[out.size()];
        for (int k = 0; k < res.length; k++) {
            res[k] = out.get(k);
        }
        return res;
    }

    public static boolean roundTripOk(byte[] in) {
        byte[] dec = decode(encode(in));
        if (dec.length != in.length) {
            return false;
        }
        for (int i = 0; i < in.length; i++) {
            if (dec[i] != in[i]) {
                return false;
            }
        }
        return true;
    }
}
