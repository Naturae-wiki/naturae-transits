---
id: geometry/vector-algebra/cross-product
title: "Cross product"
summary: "The vector product, its magnitude as an area, the right-hand rule and its component formula."
prerequisites: [geometry/vector-algebra/vector-components]
tags: [vectors, vector-product]
references:
  - title: "Light and Matter"
    author: "Benjamin Crowell"
    url: "https://www.lightandmatter.com/lm/"
    license: "CC-BY-SA-3.0"
    note: "Section \"The vector cross product\": magnitude, right-hand rule, antisymmetry, components."
status: ai-draft
generated_by: ai-model
reviews: []
---
The **cross product**, or vector product, combines two vectors into a third vector perpendicular to both. It is the operation behind [torque](../../mechanics/angular-momentum/torque.md), [angular momentum](../../mechanics/angular-momentum/angular-momentum.md), the [angular velocity vector](../../mechanics/kinematics/angular-velocity-vector.md) and the magnetic force on a moving charge.

## Definition

For vectors $\vec A$ and $\vec B$ with angle $\theta$ between them, $\vec C = \vec A\times\vec B$ is the vector with

- **magnitude** $C = AB\sin\theta$, the area of the parallelogram spanned by $\vec A$ and $\vec B$;
- **direction** perpendicular to the plane of $\vec A$ and $\vec B$, given by the **right-hand rule**: curl the fingers of the right hand from $\vec A$ towards $\vec B$ through the smaller angle, and the thumb points along $\vec C$.

The cross product vanishes when the vectors are parallel or antiparallel ($\sin\theta = 0$). Its magnitude is largest when they are perpendicular.

![The cross product $\vec A\times\vec B$ is perpendicular to both factors; its magnitude $AB\sin\theta$ equals the shaded area of the parallelogram they span.](../../../figures/geometry/vector-algebra/cross-product.svg)

## Algebraic properties

$$
\vec A\times\vec B = -\,\vec B\times\vec A, \qquad \vec A\times(\vec B + \vec C) = \vec A\times\vec B + \vec A\times\vec C, \qquad (c\vec A)\times\vec B = c\,(\vec A\times\vec B)
$$

The order matters (**anticommutativity**), and $\vec A\times\vec A = \vec 0$. The cross product is not associative: in general $(\vec A\times\vec B)\times\vec C \neq \vec A\times(\vec B\times\vec C)$.

## Component formula

For a right-handed basis, $\uI\times\uJ = \uK$, $\uJ\times\uK = \uI$, $\uK\times\uI = \uJ$, and the cross product of a unit vector with itself is zero. Expanding both vectors in [components](vector-components.md):

$$
\vec A\times\vec B = (A_yB_z - A_zB_y)\,\uI + (A_zB_x - A_xB_z)\,\uJ + (A_xB_y - A_yB_x)\,\uK
$$

which can be remembered as a determinant:

$$
\vec A\times\vec B = \begin{vmatrix} \uI & \uJ & \uK \\ A_x & A_y & A_z \\ B_x & B_y & B_z \end{vmatrix}
$$

In index notation, $(\vec A\times\vec B)_i = \varepsilon_{ijk}A_jB_k$, with the [Levi-Civita symbol](../vector-and-tensor-calculus/levi-civita-symbol.md).

**Example.** $\vec A = (1, 2, 0)$, $\vec B = (3, 1, 0)$: $\vec A\times\vec B = (0, 0, 1\cdot1 - 2\cdot3) = (0, 0, -5)$. Both vectors lie in the $xy$ plane, the product points along $-z$, and the parallelogram has area $5$. Check: $\vec A\cdot(\vec A\times\vec B) = 0$.

## Axial vectors

Under a reflection of the axes (for example $x \to -x$, $y \to -y$, $z \to -z$) the components of $\vec A$ and $\vec B$ change sign, but those of $\vec A\times\vec B$ do not. The cross product of two ordinary (polar) vectors is therefore an **axial vector**, or pseudovector. Angular velocity, angular momentum, torque and the magnetic field are axial vectors.
