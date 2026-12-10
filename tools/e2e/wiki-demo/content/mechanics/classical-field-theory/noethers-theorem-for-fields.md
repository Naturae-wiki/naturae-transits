---
id: mechanics/classical-field-theory/noethers-theorem-for-fields
title: Noether's theorem for fields
summary: Every continuous global symmetry of a field theory's action gives a current with zero divergence on solutions, and hence a conserved charge; translations give the energy-momentum tensor, phase rotations a charge.
prerequisites: [mechanics/classical-field-theory/lagrangian-density]
tags: [field-theory, symmetries, conservation-laws]
status: ai-draft
generated_by: ai-model
reviews: []
---

[Noether's theorem](../lagrangian-mechanics/noethers-theorem.md) for a system of particles turns each continuous symmetry into a conserved quantity. For fields the conservation law is local: a symmetry gives a current $j^\mu$ whose divergence vanishes, so the corresponding charge can change inside a region only by flowing through its boundary.

## Statement

Let fields $\phi_a(x)$ on spacetime, with coordinates $x^\mu$ and $\partial_\mu = \partial/\partial x^\mu$, have a [Lagrangian density](lagrangian-density.md) $\mathcal{L}(\phi_a,\partial_\mu\phi_a, x)$. Consider a one-parameter family of field transformations

$$
\phi_a(x)\to\phi_a(x) + \epsilon\,\Delta\phi_a(x) + O(\epsilon^2),
$$

with a constant (global) small parameter $\epsilon$ and a given function $\Delta\phi_a$ built from the fields and their derivatives. Suppose it is a **symmetry**: for every field configuration, not only for solutions, the density changes at most by a total divergence,

$$
\delta\mathcal{L} = \epsilon\,\partial_\mu K^\mu
$$

for some $K^\mu$ built from the fields. Then the Noether current

$$
j^\mu = \frac{\partial\mathcal{L}}{\partial(\partial_\mu\phi_a)}\,\Delta\phi_a - K^\mu
$$

(summed over $a$) satisfies $\partial_\mu j^\mu = 0$ whenever the fields obey the Euler–Lagrange equations.

**Proof.** By the chain rule, $\delta\mathcal{L} = \epsilon\big[(\partial\mathcal{L}/\partial\phi_a)\Delta\phi_a + (\partial\mathcal{L}/\partial(\partial_\mu\phi_a))\,\partial_\mu\Delta\phi_a\big]$. Writing the second term as $\partial_\mu\big(\frac{\partial\mathcal{L}}{\partial(\partial_\mu\phi_a)}\Delta\phi_a\big) - \partial_\mu\big(\frac{\partial\mathcal{L}}{\partial(\partial_\mu\phi_a)}\big)\Delta\phi_a$ gives

$$
\delta\mathcal{L} = \epsilon\left[\frac{\partial\mathcal{L}}{\partial\phi_a} - \partial_\mu\frac{\partial\mathcal{L}}{\partial(\partial_\mu\phi_a)}\right]\Delta\phi_a + \epsilon\,\partial_\mu\!\left(\frac{\partial\mathcal{L}}{\partial(\partial_\mu\phi_a)}\Delta\phi_a\right).
$$

The bracket vanishes on solutions. Equating the rest to $\epsilon\,\partial_\mu K^\mu$ gives $\partial_\mu j^\mu = 0$. $\square$

## From currents to conserved charges

With $x^0 = ct$, split $j^\mu = (j^0, \vec j)$. The equation $\partial_\mu j^\mu = 0$ is the continuity equation $\frac1c\partial_t j^0 + \nabla\cdot\vec j = 0$. Integrating over a fixed volume $V$ with the divergence theorem,

$$
\frac{\dd}{\dd t}\int_V j^0\,\dd^3x = -c\oint_{\partial V}\vec j\cdot\dd\vec A,
$$

so the charge $Q = \int j^0\,\dd^3x$ over all space is constant provided the fields fall off fast enough that the surface integral at infinity vanishes. Two remarks on the hypotheses. The current is not unique: multiplying by a constant, or adding $\partial_\lambda B^{\lambda\mu}$ with $B^{\lambda\mu} = -B^{\mu\lambda}$, gives another conserved current with the same charge (for well-behaved fields). And the theorem as stated concerns **global** symmetries. When $\epsilon$ may depend on $x$ and the action is still invariant (a gauge symmetry), Noether's second theorem applies instead: it gives identities among the field equations, and the associated charge can be written as a surface integral, as Gauss's law does for electric charge.

## Translations and phase rotations

**Spacetime translations.** Under $x^\mu\to x^\mu + a^\mu$ with constant $a^\mu$, the fields change by $\Delta\phi_a = -a^\nu\partial_\nu\phi_a$. If $\mathcal{L}$ has no explicit $x$ dependence it changes by $-a^\nu\partial_\nu\mathcal{L} = \partial_\mu(-a^\mu\mathcal{L})$, so $K^\mu = -a^\mu\mathcal{L}$, and

$$
j^\mu = -a^\nu\left[\frac{\partial\mathcal{L}}{\partial(\partial_\mu\phi_a)}\partial_\nu\phi_a - \delta^\mu{}_\nu\mathcal{L}\right] = -a^\nu\,T^\mu{}_\nu .
$$

Four independent $a^\nu$ give four conserved currents, the rows of the [energy-momentum tensor](energy-momentum-tensor.md): time translation gives energy and space translations give momentum. Lorentz transformations similarly give the conserved angular-momentum tensor, whose boost components state that the centre of energy moves uniformly.

**Phase rotations of a complex field.** In natural units ($\hbar = c = 1$) and with metric $\eta = \operatorname{diag}(1,-1,-1,-1)$, the complex Klein–Gordon field has $\mathcal{L} = \partial_\mu\phi^*\partial^\mu\phi - m^2\phi^*\phi$, unchanged by $\phi\to e^{-i\epsilon}\phi$. Treating $\phi$ and $\phi^*$ as independent, $\Delta\phi = -i\phi$, $\Delta\phi^* = i\phi^*$ and $K^\mu = 0$, so

$$
j^\mu = i\left(\phi^*\partial^\mu\phi - \phi\,\partial^\mu\phi^*\right).
$$

Coupled to electromagnetism, a multiple of this current is the electric current.

## Worked example: charge of a plane wave

Take $\phi = A\,e^{-i(\omega t - kx)}$ with real amplitude $A$ and $\omega^2 = k^2 + m^2$, which solves the Klein–Gordon equation. Then $\partial^0\phi = \partial_t\phi = -i\omega\phi$, and with $\partial^1 = -\partial_x$, $\partial^1\phi = -ik\phi$. Substituting,

$$
j^0 = i\left(-i\omega - i\omega\right)A^2 = 2\omega A^2, \qquad j^1 = 2kA^2 .
$$

With $A = 0.5$, $\omega = 2$ and $k = \sqrt3$ (so $m = 1$), the charge density is $j^0 = 1$ and the current $j^1 = 2\sqrt3\cdot 0.25 = 0.866$, both constant, so $\partial_\mu j^\mu = 0$ trivially. The ratio $j^1/j^0 = k/\omega = 0.866$ is the group velocity $\dd\omega/\dd k$ of the wave, equal to the speed $p/E$ of a particle of momentum $k$ and energy $\omega$. **Limiting case:** for $k\to 0$ the charge sits at rest, $j^1 = 0$; for $m\to 0$, $j^1/j^0\to 1$, motion at the speed of light. The complex conjugate wave $\phi = A\,e^{+i(\omega t - kx)}$ gives $j^0 = -2\omega A^2$: the sign of the charge distinguishes the two solutions, which in quantum theory describe a particle and its antiparticle.
