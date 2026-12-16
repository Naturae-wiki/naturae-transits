---
id: mechanics/gravitation-and-central-forces/reduced-mass
title: "Reduced mass"
summary: "How the two-body problem reduces to one body of mass m1 m2/(m1+m2)."
prerequisites: [mechanics/gravitation-and-central-forces/two-body-problem]
tags: [dynamics, two-body-problem]
references:
  - title: "Light and Matter"
    author: "Benjamin Crowell"
    url: "https://www.lightandmatter.com/lm/"
    license: "CC-BY-SA-3.0"
    note: "Section \"The center of mass frame of reference\"."
status: ai-draft
generated_by: ai-model
reviews: []
---
The **reduced mass** turns the problem of two bodies interacting with each other into the problem of a single body moving in a fixed potential.

## Definition

For two bodies of masses $m_1$ and $m_2$,

$$
\mu = \frac{m_1m_2}{m_1 + m_2}, \qquad \frac1\mu = \frac1{m_1} + \frac1{m_2}
$$

$\mu$ is smaller than both masses; if $m_2 \gg m_1$, $\mu \approx m_1$, and for equal masses $\mu = m/2$.

## Derivation

Let $\vec r = \vec r_1 - \vec r_2$ be the relative position, and let the bodies interact through forces $\vec F$ (on 1) and $-\vec F$ (on 2) that depend on $\vec r$. Then

$$
\ddot{\vec r} = \ddot{\vec r}_1 - \ddot{\vec r}_2 = \frac{\vec F}{m_1} + \frac{\vec F}{m_2} = \frac{\vec F}{\mu}
$$

so $\mu\,\ddot{\vec r} = \vec F(\vec r)$: the relative coordinate moves like a single particle of mass $\mu$ under the force $\vec F$. Meanwhile the [center of mass](../newtonian-dynamics/center-of-mass.md) moves uniformly if no external forces act.

## Energy and angular momentum

In the [center-of-mass frame](../newtonian-dynamics/center-of-mass-frame.md),

$$
K^* = \tfrac12\mu\,|\dot{\vec r}|^2, \qquad \vec L^* = \mu\,\vec r\times\dot{\vec r}
$$

so the energy and angular momentum of the internal motion are those of the fictitious particle of mass $\mu$.

## Examples

- **Kepler's third law corrected.** For two bodies in gravitational orbit, $T^2 = 4\pi^2a^3/[G(m_1 + m_2)]$, where $a$ is the semimajor axis of the relative orbit. For the Sun and Jupiter, the correction to $T^2 = 4\pi^2a^3/(GM_\odot)$ is about $0.1\,\%$.
- **Hydrogen atom.** The electron and the proton orbit their common center of mass. Energy levels are proportional to $\mu$, not to the electron mass $m_e$: $\mu = m_e/(1 + m_e/m_p) \approx 0.99946\,m_e$. The small difference between the spectra of hydrogen and deuterium, due to the different nuclear mass, led to the discovery of deuterium in 1931.
- **Diatomic molecule.** The vibration frequency of a molecule of two atoms bound by a spring-like force of constant $k$ is $\sqrt{k/\mu}$.

## Wobbling stars

Since each body moves around the common center of mass, a star with a planet wobbles with a small orbit of its own. Measuring this wobble through the Doppler shift of the star's light is one of the main methods for detecting exoplanets.
