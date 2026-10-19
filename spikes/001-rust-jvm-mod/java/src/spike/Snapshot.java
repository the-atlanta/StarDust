package spike;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;

/** Snapshot persistence: serialize registry, write file, read back, RLE it. */
public final class Snapshot {

    public static class SnapshotStat {
        public long bytesWritten;
        public long bytesRead;
        public int rleLength;
        public boolean rleOk;
        public int parsedEntities;
    }

    /**
     * Write the full registry snapshot, read it back, RLE the first 4 KiB,
     * re-parse the JSON, and report everything for the checksum feed.
     */
    public static SnapshotStat writeAndVerify(Registry reg, String workDir, long t) {
        SnapshotStat st = new SnapshotStat();
        String json = Json.registryToJson(reg);
        byte[] data = json.getBytes(StandardCharsets.UTF_8);
        Path path = Paths.get(workDir, "snapshot.json");
        try {
            Files.write(path, data);
            st.bytesWritten = data.length;
            byte[] back = Files.readAllBytes(path);
            st.bytesRead = back.length;

            int headLen = Math.min(4096, back.length);
            byte[] head = new byte[headLen];
            System.arraycopy(back, 0, head, 0, headLen);
            st.rleOk = Rle.roundTripOk(head);
            st.rleLength = Rle.encode(head).length;

            String text = new String(back, StandardCharsets.UTF_8);
            Json.Value v = Json.parse(text);
            st.parsedEntities = Json.countEntitiesInSnapshot(v);
        } catch (IOException e) {
            throw new RuntimeException("snapshot IO failed", e);
        }
        return st;
    }
}
