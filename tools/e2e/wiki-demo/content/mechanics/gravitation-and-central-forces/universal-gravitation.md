---
id: mechanics/gravitation-and-central-forces/universal-gravitation
title: Law of universal gravitation
summary: "Every pair of masses attracts with a force proportional to the product of the masses and inversely proportional to the square of their distance; potential energy, surface gravity and escape speed follow."
prerequisites: [mechanics/newtonian-dynamics/newtons-laws]
tags: [gravitation, central-force, potential-energy]
status: ai-draft
generated_by: ai-model
reviews: []
---

Newton's insight was that the force that makes an apple fall and the force that keeps the Moon in orbit are the same. The law he proposed in 1687 describes the attraction between any two masses.

## The law

Two point masses $m_1$ and $m_2$ at positions $\vec r_1$ and $\vec r_2$ attract each other. With $\vec r = \vec r_2 - \vec r_1$ and $r = |\vec r|$, the force on $m_2$ due to $m_1$ is

$$
\vec F_{2} = -\frac{G\,m_1 m_2}{r^2}\,\vers r, \qquad \vers r = \frac{\vec r}{r}
$$

and the force on $m_1$ is the opposite vector, as the [third law](../newtonian-dynamics/newtons-laws.md) requires. The **gravitational constant** is $G = 6.674\times 10^{-11}\unit{N\,m^2/kg^2}$. The force is attractive, central (along the line joining the masses) and falls as $1/r^2$. Dimensional check: $G m^2/r^2$ has dimensions $[M]^{-1}[L]^3[T]^{-2}\cdot[M]^2[L]^{-2} = [M][L][T]^{-2}$, a force.

**Example 1.** Two $1\unit{kg}$ masses at $1\unit{m}$ attract with $6.674\times 10^{-11}\unit{N}$, utterly negligible: gravity is visible only when at least one mass is astronomical.

A uniform spherical shell attracts external bodies as if all its mass were at its centre, and exerts no net force on a body inside it (the shell theorem). Hence a spherically symmetric Earth of mass $M$ acts on external bodies as a point mass.

## Gravitational field and surface gravity

The force on a mass $m$ at distance $r$ from a mass $M$ is $F = mg(r)$ with the field strength $g(r) = GM/r^2$. At the surface of the Earth, with $M = 5.972\times 10^{24}\unit{kg}$ and $R = 6.371\times 10^6\unit{m}$,

$$
g = \frac{GM}{R^2} \approx 9.82\unit{m/s^2}
$$

close to the measured $9.81\unit{m/s^2}$ (the small difference comes from the Earth's rotation and flattening). The independence of $g$ from $m$ is the reason all bodies fall alike: the $m$ in the force is the same as in $F = ma$.

**Example 2 (the Moon).** The Moon is at $r = 60.3\,R$. Then $g(r) = 9.82/60.3^2 \approx 2.7\times 10^{-3}\unit{m/s^2}$. The centripetal acceleration of the Moon on its orbit of radius $3.844\times 10^{8}\unit{m}$ and period $27.32$ days is $4\pi^2 r/T^2 \approx 2.7\times 10^{-3}\unit{m/s^2}$: the two agree.

## Potential energy and escape speed

The gravitational force is conservative with potential energy

$$
U(r) = -\frac{G M m}{r}
$$

where the zero is taken at infinite separation. Near the surface, expanding about $r = R + h$ gives $U \approx U(R) + mgh$ for $h \ll R$, recovering the familiar $mgh$.

A body launched from the surface escapes to infinity if its mechanical energy $E = \tfrac12 mv^2 - GMm/R \ge 0$, so the **escape speed** is

$$
v_\text{esc} = \sqrt{\frac{2GM}{R}} \approx 11.2\unit{km/s}
$$

for the Earth, independent of direction and of the mass of the projectile. Compare the speed of a circular orbit just above the surface, $\sqrt{GM/R} = v_\text{esc}/\sqrt2 \approx 7.9\unit{km/s}$. The inverse-square dependence is special: it is the only central force law, besides the harmonic one, for which all bounded orbits close.
