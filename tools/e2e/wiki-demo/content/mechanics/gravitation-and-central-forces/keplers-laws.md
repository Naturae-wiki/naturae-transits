---
id: mechanics/gravitation-and-central-forces/keplers-laws
title: Kepler's laws
summary: "Three empirical laws of planetary motion: elliptical orbits with the Sun at one focus, equal areas swept in equal times, and the period squared proportional to the semi-major axis cubed."
prerequisites: [mechanics/gravitation-and-central-forces/universal-gravitation, mechanics/angular-momentum/conservation-of-angular-momentum]
tags: [gravitation, orbits, kepler]
status: ai-draft
generated_by: ai-model
reviews: []
references:
  - author: Benjamin Crowell
    title: Simple Nature
    url: https://www.lightandmatter.com/
    license: CC-BY-SA-3.0
    note: "Chapter 2, Kepler's laws: statement of the three laws, near-circular orbits and period scaling with r^(3/2) checked."
---

Using the naked-eye observations of Tycho Brahe, Johannes Kepler found around 1609 to 1619 three regularities in the motion of the planets. They were later shown by Newton to follow from the [law of universal gravitation](universal-gravitation.md).

## The three laws

1. **Law of ellipses.** Each planet moves on an ellipse with the Sun at one focus.
2. **Law of areas.** The line from the Sun to the planet sweeps out equal areas in equal times.
3. **Law of periods.** The square of the orbital period $T$ is proportional to the cube of the semi-major axis $a$ of the ellipse, with the same constant for all planets orbiting the Sun.

The semi-major axis $a$ is half the longest diameter of the ellipse. In the circular limit it is the radius, so the third law reads $T \propto r^{3/2}$.

## Law of areas as angular momentum conservation

The gravitational force on the planet is central, so it exerts no torque about the Sun and the angular momentum $\vec L = m\,\vec r\times\vec v$ is constant. Hence the motion is in a fixed plane. In a short time $\dd t$ the radius vector sweeps the area $\dd A = \tfrac12 |\vec r\times\vec v|\,\dd t$, so

$$
\frac{\dd A}{\dd t} = \frac{L}{2m} = \text{const}
$$

where $m$ is the planet's mass and $L = |\vec L|$. This is the second law, and it holds for any central force, not only gravity. It means the planet moves faster near the Sun (perihelion) than far from it (aphelion).

## Law of periods from Newtonian gravity

For a circular orbit of radius $r$ around a mass $M \gg m$, the gravitational force provides the centripetal acceleration: $GMm/r^2 = m\,(2\pi/T)^2 r$. Solving for $T$:

$$
T^2 = \frac{4\pi^2}{GM}\,a^3
$$

with $a = r$. For ellipses the same formula holds with $a$ the semi-major axis, as shown in the discussion of [orbits](orbits.md). The constant depends only on the central mass $M$, which is why it is the same for all planets in the solar system. If the planet's mass is not negligible, $M$ is replaced by $M + m$.

**Example 1 (Earth).** With $a = 1.496\times 10^{11}\unit{m}$ and $M_\odot = 1.989\times 10^{30}\unit{kg}$, $T = 2\pi\sqrt{a^3/(GM_\odot)} \approx 3.156\times 10^7\unit{s} \approx 365.2$ days.

**Example 2 (Mars).** Taking $a_\text{Mars} = 1.524\unit{AU}$, the ratio with Earth's gives $T = 1.524^{3/2} \approx 1.881$ years.

Dimensional check: $a^3/(GM)$ has dimensions $[L]^3/([L]^3[T]^{-2}) = [T]^2$.

The laws also apply to moons around a planet and to satellites around the Earth, with the appropriate central mass: a satellite at $a = 7000\unit{km}$ has $T = 2\pi\sqrt{(7\times10^6)^3/3.986\times10^{14}} \approx 5800\unit{s}$, about 97 minutes.
