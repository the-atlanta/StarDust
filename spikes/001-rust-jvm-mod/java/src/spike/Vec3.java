package spike;

/**
 * Minimal 3D double vector. Operation order is fixed so the Rust port
 * performs the exact same IEEE-754 double operations in the same order.
 * No transcendental functions: square root uses a fixed-iteration Newton
 * refinement so both sides agree bit-for-bit.
 */
public final class Vec3 {
    public double x;
    public double y;
    public double z;

    public Vec3(double x, double y, double z) {
        this.x = x;
        this.y = y;
        this.z = z;
    }

    public Vec3 copy() {
        return new Vec3(x, y, z);
    }

    public void addAssign(Vec3 o) {
        this.x += o.x;
        this.y += o.y;
        this.z += o.z;
    }

    public void addScaledAssign(Vec3 o, double k) {
        this.x += o.x * k;
        this.y += o.y * k;
        this.z += o.z * k;
    }

    public void scaleAssign(double k) {
        this.x *= k;
        this.y *= k;
        this.z *= k;
    }

    public double dot(Vec3 o) {
        return x * o.x + y * o.y + z * o.z;
    }

    public double lengthSq() {
        return x * x + y * y + z * z;
    }

    public double distanceSq(Vec3 o) {
        double dx = x - o.x;
        double dy = y - o.y;
        double dz = z - o.z;
        return dx * dx + dy * dy + dz * dz;
    }

    public Vec3 lerp(Vec3 o, double t) {
        return new Vec3(
                x + (o.x - x) * t,
                y + (o.y - y) * t,
                z + (o.z - z) * t);
    }

    /**
     * Deterministic sqrt: Newton refinement from a fixed initial guess,
     * 6 iterations, only + - * / involved. Identical on both sides.
     */
    public static double sqrtNewton(double v) {
        if (v <= 0.0) {
            return 0.0;
        }
        double g = v >= 1.0 ? v : 1.0;
        for (int i = 0; i < 6; i++) {
            g = 0.5 * (g + v / g);
        }
        return g;
    }

    /** Returns a normalized copy; zero vector maps to zero vector. */
    public Vec3 normalized() {
        double ls = lengthSq();
        if (ls == 0.0) {
            return new Vec3(0.0, 0.0, 0.0);
        }
        double inv = 1.0 / sqrtNewton(ls);
        return new Vec3(x * inv, y * inv, z * inv);
    }

    /** Reflect the component against +/- bound; returns true if bounced. */
    public static boolean bounceAxis(double[] pos, double[] vel, int axis, double bound) {
        if (pos[axis] > bound) {
            pos[axis] = bound;
            vel[axis] = -vel[axis];
            return true;
        } else if (pos[axis] < -bound) {
            pos[axis] = -bound;
            vel[axis] = -vel[axis];
            return true;
        }
        return false;
    }
}
