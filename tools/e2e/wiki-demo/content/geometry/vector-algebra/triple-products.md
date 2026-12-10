---
id: geometry/vector-algebra/triple-products
title: "Triple products"
summary: "The scalar triple product as a volume and the vector triple product identity."
prerequisites: [geometry/vector-algebra/dot-product, geometry/vector-algebra/cross-product]
tags: [vectors]
status: ai-draft
generated_by: ai-model
reviews: []
---
Combining a dot product and a cross product, or two cross products, gives two **triple products** that appear throughout mechanics and electromagnetism.

## Scalar triple product

$$
\vec A\cdot(\vec B\times\vec C)
$$

is a scalar. Its absolute value is the **volume of the parallelepiped** with edges $\vec A$, $\vec B$, $\vec C$: $|\vec B\times\vec C|$ is the area of the base and $\vec A\cdot\vers{n}$ the height along the normal $\vers{n}$ to it. The sign is positive when $\vec A$, $\vec B$, $\vec C$ form a right-handed set.

In components it is a determinant:

$$
\vec A\cdot(\vec B\times\vec C) = \begin{vmatrix} A_x & A_y & A_z \\ B_x & B_y & B_z \\ C_x & C_y & C_z \end{vmatrix}
$$

Properties of determinants give its symmetries: it is unchanged by a cyclic permutation and changes sign when two vectors are swapped,

$$
\vec A\cdot(\vec B\times\vec C) = \vec B\cdot(\vec C\times\vec A) = \vec C\cdot(\vec A\times\vec B) = -\,\vec A\cdot(\vec C\times\vec B)
$$

It vanishes if and only if the three vectors are **coplanar** (linearly dependent).

## Vector triple product

$$
\vec A\times(\vec B\times\vec C) = \vec B\,(\vec A\cdot\vec C) - \vec C\,(\vec A\cdot\vec B)
$$

often remembered as "BAC minus CAB". The result lies in the plane of $\vec B$ and $\vec C$, since $\vec B\times\vec C$ is perpendicular to that plane and crossing with it brings the vector back into the plane.

**Proof.** In index notation, $[\vec A\times(\vec B\times\vec C)]_i = \varepsilon_{ijk}A_j\varepsilon_{klm}B_lC_m$. With the identity $\varepsilon_{ijk}\varepsilon_{klm} = \delta_{il}\delta_{jm} - \delta_{im}\delta_{jl}$ of the [Levi-Civita symbol](../vector-and-tensor-calculus/levi-civita-symbol.md) this becomes $B_iA_jC_j - C_iA_jB_j$, which is the identity.

## Uses

- The volume of a crystal unit cell with edges $\vec a_1$, $\vec a_2$, $\vec a_3$ is $|\vec a_1\cdot(\vec a_2\times\vec a_3)|$.
- The centripetal acceleration in a rotating body, $\vec\omega\times(\vec\omega\times\vec r) = \vec\omega(\vec\omega\cdot\vec r) - \omega^2\vec r$, points towards the axis: this term gives the [centrifugal force](../../mechanics/kinematics/centrifugal-force.md).
- The angular momentum of a rigid body, $\sum m\,\vec r\times(\vec\omega\times\vec r)$, expands with the same identity into the [inertia tensor](../../mechanics/rigid-body/inertia-tensor.md).
