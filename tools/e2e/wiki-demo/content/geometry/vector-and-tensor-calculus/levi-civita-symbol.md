---
id: geometry/vector-and-tensor-calculus/levi-civita-symbol
title: Levi-Civita symbol
summary: The totally antisymmetric symbol used to express cross products, determinants and curls in index notation.
prerequisites: [geometry/vector-and-tensor-calculus/index-notation]
tags: [tensors, index-notation, cross-product]
status: ai-draft
generated_by: ai-model
reviews: []
---

The Levi-Civita symbol $\varepsilon_{ijk}$ encodes the orientation of three-dimensional space. With the summation convention of [index notation](index-notation.md) it expresses cross products, curls and determinants in a few symbols.

## Definition

The symbol is defined by $\varepsilon_{123}=+1$, and it changes sign whenever two indices are swapped. Hence

$$
\varepsilon_{ijk}=\begin{cases}+1&(i,j,k)\text{ an even permutation of }(1,2,3)\\-1&\text{an odd permutation}\\0&\text{any two indices equal}\end{cases}
$$

So $\varepsilon_{123}=\varepsilon_{231}=\varepsilon_{312}=1$, $\varepsilon_{132}=\varepsilon_{213}=\varepsilon_{321}=-1$, and the remaining $21$ of the $27$ components vanish. Cyclic shifts preserve it: $\varepsilon_{ijk}=\varepsilon_{jki}$.

## Cross product, curl and determinant

$$
(\vec A\times\vec B)_i=\varepsilon_{ijk}A_jB_k,\qquad (\nabla\times\vec A)_i=\varepsilon_{ijk}\partial_jA_k,\qquad \det M=\varepsilon_{ijk}M_{1i}M_{2j}M_{3k}
$$

The triple product is $\vec A\cdot(\vec B\times\vec C)=\varepsilon_{ijk}A_iB_jC_k$, the volume of the parallelepiped spanned by the three vectors.

## The contraction identity

Contracting one index of two symbols gives

$$
\varepsilon_{ijk}\varepsilon_{imn}=\delta_{jm}\delta_{kn}-\delta_{jn}\delta_{km}
$$

and contracting two gives $\varepsilon_{ijk}\varepsilon_{ijn}=2\delta_{kn}$. These identities prove most vector identities. For instance, the "BAC-CAB" rule:

$$
[\vec A\times(\vec B\times\vec C)]_i=\varepsilon_{ijk}A_j\varepsilon_{kmn}B_mC_n=(\delta_{im}\delta_{jn}-\delta_{in}\delta_{jm})A_jB_mC_n=B_i(\vec A\cdot\vec C)-C_i(\vec A\cdot\vec B)
$$

where $\varepsilon_{ijk}\varepsilon_{kmn}=\varepsilon_{kij}\varepsilon_{kmn}$ was used.

**Example.** Take $\vec A=(1,0,0)$, $\vec B=(0,1,0)$. Then $(\vec A\times\vec B)_3=\varepsilon_{3jk}A_jB_k=\varepsilon_{312}A_1B_2=1$ and the other components are zero, so $\vec A\times\vec B=\uK$. Check with the contraction identity: $\varepsilon_{ijk}\varepsilon_{ijk}=6$ (six non-zero components each squaring to $1$), and $2\delta_{kk}=2\cdot3=6$.

**Another check.** The curl identity $\nabla\times(\nabla f)=\vec0$ follows because $\varepsilon_{ijk}\partial_j\partial_kf$ contracts an antisymmetric symbol with a symmetric object (the order of partial derivatives does not matter), which gives zero.

**Limiting case.** In two dimensions the analogue $\varepsilon_{ij}$ with $\varepsilon_{12}=1$ gives the scalar $A_1B_2-A_2B_1$, the planar cross product.
