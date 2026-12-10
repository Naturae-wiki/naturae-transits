---
id: mechanics/angular-momentum/conservation-of-angular-momentum
title: "Conservation of angular momentum"
summary: "Angular momentum is constant when the net torque vanishes, as for central forces."
prerequisites: [mechanics/angular-momentum/angular-momentum-theorem]
tags: [dynamics, rotation, angular-momentum, conservation-laws]
references:
  - title: "Light and Matter"
    author: "Benjamin Crowell"
    url: "https://www.lightandmatter.com/lm/"
    license: "CC-BY-SA-3.0"
    note: "Section \"Conservation of Angular Momentum\"."
  - title: "Simple Nature"
    author: "Benjamin Crowell"
    url: "https://www.lightandmatter.com/sn/"
    license: "CC-BY-SA-3.0"
    note: "Ch. 4, section \"Application to planetary motion\"."
status: ai-draft
generated_by: ai-model
reviews: []
---
If the net torque about a point is zero, the [angular momentum](angular-momentum.md) about that point is constant. Like momentum and energy conservation, this is one of the fundamental conservation laws of physics.

## Statement

From the [angular momentum theorem](angular-momentum-theorem.md), $\dd\vec L_O/\dd t = \vec\tau_O$. If $\vec\tau_O = \vec 0$,

$$
\vec L_O = \text{const}
$$

Both magnitude and direction are conserved. Partial conservation also holds: if the torque has no component along an axis, the angular momentum about that axis is conserved.

## Central forces

A force always directed towards (or away from) a fixed centre $O$ has zero torque about $O$, since $\vec r \parallel \vec F$. So under any [central force](../gravitation-and-central-forces/central-forces.md):

- the motion takes place in a fixed plane, perpendicular to $\vec L$;
- $r^2\dot\theta$ is constant: the radius sweeps equal areas in equal times, **Kepler's second law**, valid for any central force, not only gravity.

A planet therefore moves fastest at perihelion and slowest at aphelion: $r_p v_p = r_a v_a$.

## Changing the moment of inertia

For a system rotating about a fixed axis, $L = I\omega$. If internal forces change the [moment of inertia](../rigid-body/moment-of-inertia.md) $I$ while external torques are negligible, $\omega$ changes in inverse proportion:

$$
I_1\omega_1 = I_2\omega_2
$$

- A figure skater pulling in her arms can spin several times faster.
- A diver tucks to rotate quickly and opens out to slow down before entering the water.
- A collapsing star spins up enormously: a pulsar can rotate hundreds of times per second.

**Example.** A skater spins at $2.0\unit{rev/s}$ with $I = 3.0\unit{kg\,m^2}$ and pulls in her arms to $I = 1.0\unit{kg\,m^2}$: she then spins at $6.0\unit{rev/s}$. Her kinetic energy $\frac12 I\omega^2 = L^2/(2I)$ triples; the extra energy comes from the work her muscles do pulling her arms in.

## Symmetry

At the deepest level, conservation of angular momentum follows from the isotropy of space, the fact that the laws of physics do not single out any direction. This is a consequence of [Noether's theorem](../lagrangian-mechanics/noethers-theorem.md).
