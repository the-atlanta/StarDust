import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassVisitor;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.commons.ClassRemapper;
import org.objectweb.asm.commons.Remapper;

import java.io.*;
import java.util.*;
import java.util.jar.*;

/**
 * Релокатор rcj-jar: переименовывает сегменты пакетов, совпадающие с ключевыми
 * словами Java (int→int_, float→float_, ...), иначе FML/JPMS отвергает мод.
 * Классы в default-пакете уносятся в rcjroot/.
 *
 * Два прохода: (1) собрать ПОЛНУЮ карту переименований из списка классов jar,
 * (2) переписать байткод. Строковые константы (Class.forName из rcj-runtime)
 * ремапятся только при ТОЧНОМ совпадении с известным классом — иначе обычные
 * сообщения ("could not copy managed Rust value") получали бы ложный префикс.
 */
public class RelocateRj {
    static final Set<String> KEYWORDS = new HashSet<>(Arrays.asList(
            "abstract","assert","boolean","break","byte","case","catch","char","class",
            "const","continue","default","do","double","else","enum","extends","final",
            "finally","float","for","goto","if","implements","import","instanceof","int",
            "interface","long","native","new","package","private","protected","public",
            "return","short","static","strictfp","super","switch","synchronized","this",
            "throw","throws","transient","try","void","volatile","while","true","false",
            "null","var","yield","record","sealed","permits"));

    /** slashed internal name → renamed slashed internal name (null если без изменений). */
    static String mapName(String internalSlashed) {
        if (internalSlashed.indexOf('/') < 0) {
            return "rcjroot/" + internalSlashed;
        }
        String[] parts = internalSlashed.split("/");
        StringBuilder sb = new StringBuilder();
        boolean changed = false;
        for (int i = 0; i < parts.length; i++) {
            if (i > 0) sb.append('/');
            String p = parts[i];
            if (i < parts.length - 1 && KEYWORDS.contains(p)) {
                sb.append(p).append('_');
                changed = true;
            } else {
                sb.append(p);
            }
        }
        return changed ? sb.toString() : null;
    }

    public static void main(String[] args) throws Exception {
        File in = new File(args[0]);
        File out = new File(args[1]);

        // Проход 1: содержимое jar + карта переименований.
        Map<String, byte[]> entries = new LinkedHashMap<>();
        Map<String, String> rename = new HashMap<>(); // slashed old → slashed new
        try (JarFile jar = new JarFile(in)) {
            Enumeration<JarEntry> en = jar.entries();
            while (en.hasMoreElements()) {
                JarEntry e = en.nextElement();
                entries.put(e.getName(), jar.getInputStream(e).readAllBytes());
            }
        }
        for (String name : entries.keySet()) {
            if (name.endsWith(".class")) {
                String internal = name.substring(0, name.length() - 6);
                String mapped = mapName(internal);
                if (mapped != null) {
                    rename.put(internal, mapped);
                }
            }
        }
        // Точные формы для строковых констант.
        Set<String> knownSlashed = rename.keySet();
        Set<String> knownDotted = new HashSet<>();
        for (String s : knownSlashed) knownDotted.add(s.replace('/', '.'));

        Remapper remapper = new Remapper() {
            @Override
            public String map(String internalName) {
                return rename.getOrDefault(internalName, internalName);
            }

            @Override
            public Object mapValue(Object value) {
                if (value instanceof String s) {
                    if (knownSlashed.contains(s)) {
                        return rename.get(s);
                    }
                    String dotted = s;
                    if (knownDotted.contains(dotted)) {
                        return rename.get(dotted.replace('.', '/')).replace('/', '.');
                    }
                    return value;
                }
                return super.mapValue(value);
            }
        };

        try (OutputStream fos = new FileOutputStream(out);
             BufferedOutputStream bos = new BufferedOutputStream(fos);
             JarOutputStream jos = new JarOutputStream(bos)) {
            for (Map.Entry<String, byte[]> en : entries.entrySet()) {
                String name = en.getKey();
                byte[] data = en.getValue();
                if (name.endsWith(".class")) {
                    String internal = name.substring(0, name.length() - 6);
                    String mapped = rename.get(internal);
                    if (mapped != null) {
                        name = mapped + ".class";
                    }
                    ClassReader cr = new ClassReader(data);
                    ClassWriter cw = new ClassWriter(0);
                    ClassVisitor cv = new ClassRemapper(cw, remapper);
                    cr.accept(cv, 0);
                    data = cw.toByteArray();
                } else if (name.equals("META-INF/MANIFEST.MF")) {
                    continue; // манифест пересоздаст сборка мода
                }
                jos.putNextEntry(new JarEntry(name));
                jos.write(data);
                jos.closeEntry();
            }
        }
        System.out.println("renamed classes: " + rename.size() + " → " + out);
    }
}
