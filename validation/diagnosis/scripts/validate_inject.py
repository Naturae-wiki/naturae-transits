# Trapezoid model of validate/inject.rs (numpy).
import numpy as np
def trap(dt, dur, depth):
    half = dur / 2; ramp = dur / 10; a = np.abs(dt)
    return np.where(a >= half, 1.0, np.where(a <= half - ramp, 1 - depth, 1 - depth * (half - a) / ramp))
def trapezoid_periodic(t, P, t0, dur, depth):
    ph = np.mod(t - t0, P)
    m = trap(np.minimum(ph, P - ph), dur, depth)
    return np.where(np.isfinite(t), m, 1.0)
def trapezoid_single(t, c, dur, depth):
    return np.where(np.isfinite(t), trap(t - c, dur, depth), 1.0)
